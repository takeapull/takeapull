# Watt Commons — dataset design

Draft v0. Nothing is collected yet. Expect breaking changes until the first public snapshot.

## What the data is for

The schema is built backwards from the questions it should answer:

1. **What is this rider's FTP and power-duration curve right now**, without a test?
2. **Will this rider complete this workout today?** Difficulty and failure prediction.
3. **Which workout should come next?** Recommendation, which needs logged choices and not only outcomes.
4. **How do fatigue, readiness and fitness move over weeks?**
5. Secondary: how do trainers and power meters behave (accuracy, ERG response)?

## Design rules

- **Prescribed, executed, perceived.** Every native session carries the planned workout, what happened, and how it felt.
- **Raw first.** Derived metrics are published for convenience and can always be recomputed from raw data with open code.
- **Longitudinal.** A stable pseudonymous rider ID links sessions over years. Without it, questions 1 and 4 cannot be answered.
- **App-agnostic.** Any app can produce this format. Each record names the app that made it.
- **Taken out on the device.** Names, addresses, positions, serial numbers and the real date never leave it, and the intake never receives more than what is published. What is left is not anonymous: a random number ties a rider's rides together, and coarse facts such as a five-year band of birth and the weight go along.
- **Optional by default.** Only a small core is required. A missing value is null, never zero.
- **No free text.** Free text leaks identity. Every answer is a number or an enum.

Units are SI: watts, seconds, bpm, rpm, kg, °C. Enums are lower-case snake case.

## Donation tiers

Each session carries a `tier` so users of the data can filter:

| tier | content |
|---|---|
| `full` | native recording with prescription, streams and post-ride survey |
| `recorded` | native recording with prescription and streams, no survey |
| `history` | imported activity (FIT, GoldenCheetah and so on): streams only, no prescription |

## Entities

```
athlete ─┬─< profile_snapshot        time-varying rider facts (weight, FTP, zones)
         └─< session ─┬─ setup        equipment and environment
                      ├─ survey_pre   optional check-in
                      ├─ survey_post  effort and outcome
                      ├─< stream      1 Hz samples
                      ├─< rr_interval beat-to-beat (HRV)
                      ├─< event       pauses, intensity changes, drops
                      └─> workout ─< workout_step   the prescription
```

The app does not record all of this today. A field with "(not yet)" behind its name is missing from the files of today, or null in them. The other fields of `setup`, `workout`, `workout_step`, `session`, `survey_post`, `stream`, `rr_interval` and `event` are recorded. Nothing of `athlete`, `profile_snapshot` and `survey_pre` is.

### athlete

One row per donor.

| field | type | notes |
|---|---|---|
| `athlete_id` | uuid | random, generated on device, derived from nothing; resetting it creates a new identity |
| `schema_version` | string | |
| `consent_version` | string | consent text the donor agreed to |
| `consent_scopes` | set | any of `streams`, `profile`, `surveys`, `hrv`, `history` |
| `sex` | enum | `female`, `male`, `other`; optional |
| `birth_year_band` | string | 5-year band, for example `1985-1989` |
| `hemisphere` | enum | `north`, `south`; needed to read seasons |
| `region` | enum | continent level; optional |
| `experience_band` | enum | years of structured training: `lt1`, `1_3`, `3_5`, `5_10`, `gt10` |
| `discipline` | enum | `road`, `tt_tri`, `mtb`, `gravel`, `cx`, `track`, `indoor_only`, `other` |
| `level` | enum | `fitness`, `events`, `amateur_racing`, `elite` |

### profile_snapshot

A new row whenever a value changes. Sessions join to the latest snapshot at or before their date.

| field | type | notes |
|---|---|---|
| `athlete_id`, `date` | | shifted date, see [what is taken out](#what-is-taken-out-on-the-device) |
| `weight_kg` | int | rounded to 1 kg |
| `height_cm` | int | rounded to 5 cm |
| `ftp_w` | int | |
| `ftp_source` | enum | `ramp_test`, `test_20min`, `test_8min`, `long_test`, `lab`, `estimated`, `manual`, `app_default`. `manual` is a value that the rider entered without saying where it comes from, `app_default` the one that the app begins with and that nobody has changed. A value of `app_default` is a guess and no measurement |
| `ftp_estimator` | string | app and version when `ftp_source = estimated` |
| `ftp_accepted` | bool | a suggested value was accepted (true) or overridden (false) |
| `max_hr`, `resting_hr`, `lthr` | int | |
| `power_zone_model`, `hr_zone_model` | enum + bounds | model name and zone boundaries |
| `weekly_hours_band` | enum | planned training volume |
| `goal` | enum | `general_fitness`, `event`, `race`, `weight`, `return_from_break` |
| `weeks_to_goal_band` | enum | optional |

### setup

One row per session. Hardware and environment explain a large share of the noise in power and heart rate.

| field | type | notes |
|---|---|---|
| `trainer_make`, `trainer_model`, `trainer_firmware`, `trainer_hardware` | string | what the trainer says in its Device Information Service: maker, model, and the revisions of firmware and hardware. Never the serial number or BLE name: see below. Null for a trainer that does not say it |
| `trainer_type` (not yet) | enum | `direct_drive`, `wheel_on`, `smart_bike`, `rollers`, `none` |
| `control_protocol` | enum | `ftms`, `wahoo_ext`, `tacx_fec_ble`, `ant_fec`, `none`. `ftms` where the trainer has a control point of the Fitness Machine Service, `none` where it is only listened to, null on the simulator |
| `power_source` | enum | `trainer`, `crank`, `spider`, `pedals_dual`, `pedals_single`, `hub`, `virtual`. Null for a device that has only the Cycling Power Service, because that may be a trainer or a power meter |
| `pm_make`, `pm_model` (not yet) | string | external power meter, if any |
| `power_match` (not yet) | bool | external power meter drives the trainer target |
| `hr_sensor_type` (not yet) | enum | `chest`, `arm_optical`, `wrist_optical` |
| `hr_make`, `hr_model`, `hr_firmware`, `hr_hardware` | string | the same of the heart-rate sensor |
| `cadence_source` | enum | `trainer_estimate`, `sensor`, `power_meter`. `trainer_estimate` is every cadence that the trainer itself sends; null while it has sent none above 0, and where `power_source` is null |
| `calibrated_this_session` (not yet) | bool | spindown or zero offset performed |
| `minutes_since_calibration` (not yet) | int | |
| `indoor` | bool | |
| `fan` (not yet) | enum | `none`, `light`, `strong` |
| `room_temp_c`, `humidity_pct` (not yet) | int | from a sensor or entered by the rider |
| `altitude_band` (not yet) | enum | `0_500`, `500_1000`, `1000_1500`, `1500_2000`, `gt2000` metres |
| `source_app`, `source_app_version` | string | the version is that of the release, with a plus sign and the commit of the source where the build knew it: `0.1.0+4781ac4f0`. Changes that were not committed are not told |
| `os_family` | enum | `linux`, `macos`, `windows`, `android`, `ios` |
| `recording_device` (not yet) | string | make and model of the original head unit, for imports |

Make, model and revisions of the trainer and the heart-rate sensor are read when the ride is over: those of the sensor at its end, those of the trainer after it has confirmed that it lets go. The link has to be still there, the question takes at most two seconds, and it is asked once per device in a run of the app. The session is stored before that, and the answers are added to it. Later rides of the same run on the same device have them from the start.

They are filled when the device has answered after this ride or after an earlier one of the same run. They are null when the device does not say them or did not answer in time, when its link was lost as the ride ended, when a trainer had not confirmed that it lets go, and when the app was closed with the ride or before the answer came. If only a part came in time, that part is kept.

The Serial Number (0x2A25) and the System ID (0x2A23) are never read. Because a maker can put such a number into another field, a text is left out as a whole, and stays null, if it

- contains the number that tells the device from others of its model. In the name under which a device advertises that is the last word, if it has four or more characters and a digit, or only hexadecimal digits: `1234` in `Van Rysel D500 1234`, `1A2B` in `KICKR CORE 1A2B`. The rest of the name is what the maker sells, so the model `D500` is kept;
- has a word that may be such a number, where the name has none or is not known. The first word is a model, unless it begins with a digit;
- has five or more digits in a row, or six or more hexadecimal ones with a decimal digit among them. Spaces, hyphens, colons and underscores between them do not count from six digits or eight hexadecimal ones on, and dots do not from eight on in groups of one length, as in an address;
- is longer than 40 characters, or is not plain text.

Letters followed by one to three digits, as in `HRM200`, are a model and not a number, unless the letters can be hexadecimal digits too.

Where a text may be a model or a number, it is left out. That loses some harmless ones: `D500` of a device that calls itself `Van Rysel D500` and nothing after it, a model with four digits such as `Edge 1040` of a device with no number in its name, and a revision that is a date or has a part with five digits. The rule has not been tried on many devices yet. If the rider changes the trainer or the sensor during a ride, the session describes the one that was used last.

### workout and workout_step

The prescription. `workout_id` is a hash of the normalised step list, so the same workout ridden by different riders, or imported from different files, joins on one ID. The normalisation is under "Workout ID" below.

| field | type | notes |
|---|---|---|
| `workout_id` | hash | content-addressed; 64 lower-case hex digits |
| `origin` | enum | `open_library`, `user_created`, `imported_zwo`, `imported_erg`, `imported_mrc`, `imported_fit`, `generated`, `unknown`. A workout whose `workout_id` is that of an open-library workout is `open_library`, whichever way it was loaded: picked from the library, or read from a file with the same steps. The five-minute show ride of the simulator is `unknown`: it comes with the app, but it is neither in the library nor the rider's own. Taken from the list there, it has the `choice` `library` like the workouts beside it. Its sessions have the `source` `simulator` and are never donated |
| `generator` (not yet) | string | algorithm and version when `origin = generated` |
| `name` | string | only for open-library workouts, and then the library's name for that `workout_id`, never the name a file gave it; null otherwise |
| `category` | enum | `recovery`, `endurance`, `tempo`, `sweet_spot`, `threshold`, `vo2max`, `anaerobic`, `sprint`, `mixed`, `test_ramp`, `test_20min`, `free_ride` |
| `planned_duration_s`, `planned_intensity`, `planned_load` | number | computed from the step targets; see "Planned metrics" below |

Steps:

| field | type | notes |
|---|---|---|
| `workout_id`, `step_index` | | `step_index` counts from 0 in playing order |
| `block_id`, `repeat_index` | int | which repeat group the step belongs to and which pass, both from 0; null outside a repeat |
| `kind` | enum | `steady`, `ramp`, `free`, `rest`; `free` and `rest` have no target |
| `role` | enum | `warmup`, `work`, `recovery`, `cooldown`, `test`; when an imported file does not say, `recovery` for a step whose target stays below 55 % of FTP and `work` otherwise |
| `duration_s` | int | greater than 0 |
| `target_kind` | enum | `pct_ftp`, `watts`, `pct_max_hr`, `rpe`, `slope`, `resistance`, `none`; `none` for `free` and `rest` |
| `target_start`, `target_end` | number | equal for steady steps, null when `target_kind = none`; a share is in percent, so 95 means 95 % |
| `cadence_low`, `cadence_high` | int | rpm, optional; both or neither, equal for a single cadence |

Repeats are expanded: every pass through a repeated block is its own row, with the block's `block_id` and the pass in `repeat_index`.

#### Playing a step

The target is played as one value per second. A ramp starts on `target_start` in its first second and ends on `target_end` in its last; at second `k` of a ramp of `d` seconds the target is `target_start + (target_end - target_start) * k / (d - 1)`, and a one-second ramp plays `target_start`. A power target in watts is `target / 100 * ftp_used_w` for `pct_ftp` and the target itself for `watts`, multiplied in both cases by `intensity_scale_pct / 100`. Free and rest steps, and targets that are not power, have no power target: ERG is off.

#### Planned metrics

`planned_duration_s` is the sum of the step durations. `planned_intensity` and `planned_load` apply the definitions under "derived" to the 1 Hz target trace at an intensity scaling of 100 %, as if the rider had held every target exactly. A second without a power target counts as 0 W. When every target is a share of FTP, the result does not depend on FTP.

#### Workout ID

`workout_id` identifies what the trainer is asked to do, not how a file describes it. Name, description, category, origin, generator, roles, `block_id` and `repeat_index` are left out, because formats differ in which of them they can express.

1. Steps are taken in playing order; a step of 0 seconds is dropped.
2. Each step becomes seven fields: `kind`, `duration_s`, `target_kind`, `target_start`, `target_end`, `cadence_low`, `cadence_high`.
3. Targets are rounded to whole units of their kind: whole percent for `pct_ftp`, `pct_max_hr` and `resistance`, whole watts, whole RPE points, and tenths of a percent for `slope`, written as an integer count of tenths. The rounding is `floor(v * s + 0.501)`, with `s` = 10 for `slope` and 1 for the others: the nearest integer, halves up. The extra 0.001 makes values written by tools that store single-precision floats, such as `0.88499999` for 88.5 %, round like the decimal they stand for.
4. A steady step takes `target_end = target_start`. A ramp whose rounded start and end are equal becomes `steady`. A `free` or `rest` step has `target_kind = none` and empty targets.
5. Consecutive steps that are `steady`, `free` or `rest` and equal in every field but `duration_s` merge into one step with the summed duration. Ramps are never merged.
6. Each step is written as one line: the seven fields in the order of step 2, separated by commas, with enums as their schema values, numbers as decimal integers without leading zeros or a plus sign, a null as an empty field, and a line feed at the end.
7. The text is the line `watt-commons/workout-id/v1`, a line feed, and the step lines, encoded as UTF-8.
8. `workout_id` is the SHA-256 of that text, written as 64 lower-case hex digits.

For example, a warm-up ramp from 50 to 75 % over 10 minutes, three times 12 minutes at 95 % with 5 minutes at 50 % between them, and a cool-down from 75 to 50 % over 10 minutes is hashed as:

```
watt-commons/workout-id/v1
ramp,600,pct_ftp,50,75,,
steady,720,pct_ftp,95,95,,
steady,300,pct_ftp,50,50,,
steady,720,pct_ftp,95,95,,
steady,300,pct_ftp,50,50,,
steady,720,pct_ftp,95,95,,
steady,300,pct_ftp,50,50,,
ramp,600,pct_ftp,75,50,,
```

and its `workout_id` is `426d5eb7803b949707a8f9e1ab613ed2193fc9096d709d5e558e3b91105ce839`. A change to these rules that changes any ID needs a new version line.

### session

| field | type | notes |
|---|---|---|
| `schema_version` | int | the version of this schema that the session was recorded in, see "Schema versions" below; 0 for a file without the field |
| `session_id`, `athlete_id` (not yet), `workout_id` | | `workout_id` is null for `history` tier and free rides |
| `tier` | enum | see donation tiers |
| `date`, `weekday`, `local_hour` | | shifted date; weekday and hour of day are preserved. `date` is `YYYY-MM-DD`, `weekday` is 1 (Monday) to 7 (Sunday) as in ISO 8601, `local_hour` is 0 to 23 |
| `started_at` | string | local only, never donated: the start in UTC, RFC 3339, to the second; the export to FIT needs it. Before a donation it is dropped and `date` is shifted |
| `sport` | enum | `cycling` for now |
| `mode` | enum | `erg`, `resistance`, `slope`, `free`. Today always `erg`, also for a workout without power targets and for a trainer that the app does not control: `erg_on` in the stream and `control_protocol` tell those apart |
| `ftp_used_w` | int | the FTP the targets were scaled from |
| `ftp_source` | enum | where that comes from, as in `profile_snapshot`; today `manual`, `app_default` or null |
| `max_hr` | int | the maximum heart rate that the rider had set, in bpm |
| `intensity_scale_pct` | int | workout scaling chosen before the start, 100 by default |
| `target_lead_s` | int | so many seconds before a step with a higher target the app asked the trainer for that target, so that the brake is there when the step begins: 1 today, 0 in a file without the field. Not from a step without a target, and not in the first five seconds after a pause. `target_power_w` does not show it: it keeps the target of the step in these seconds, while power may rise |
| `planned_duration_s`, `elapsed_s`, `pedaling_s` | int | `elapsed_s` runs from the first second to the end, pauses included: the number of `stream` rows. Seconds in which the computer slept may be missing from it, see `clock_gap` under "event". `pedaling_s` counts the rows outside pauses with a cadence above 0, or with 10 W or 8 km/h and more when there is no cadence |
| `completed` | bool | the ride reached the end of the workout and no step was skipped: `end_reason` is `completed` and `skipped_step_count` is 0. Ending early or skipping a step makes it false. Pauses and a changed intensity do not: `pause_count`, `intensity_change_count` and the events describe those, and what was done with the power is in the stream |
| `completion_fraction` | float | share of planned work done: the planned target of every workout second played, at an intensity scaling of 100 %, over the planned target of the whole workout. A workout without power targets counts seconds instead |
| `end_reason` | enum | `completed`, `stopped_early`, `extended`, `device_lost`, `app_closed`. `completed` here says only how the session stopped: the workout clock reached the end of the workout, which it also does when the last steps are skipped. Whether the workout was ridden in full is the `completed` field |
| `pause_count`, `pause_total_s` | int | |
| `intensity_change_count`, `skipped_step_count` | int | the intensity changes by 1 % at a time, and each time counts: from 100 to 103 % is 3 |
| `erg_stall_count` | int | cadence collapse under ERG ("spiral of death") |
| `sensor_drop_count`, `sensor_drop_total_s` | int | from `sensor_drop` and `sensor_reconnect` events; a drop still open at the end counts until the end |
| `plan_id`, `plan_week`, `plan_day` (not yet) | | position inside a training plan, if any; `plan_id` is a hash |
| `scheduled` | bool | whether the workout was on the rider's calendar for that day and was ridden as offered; the same as a `choice` of `planned`. Null for a ride from the command line, which does not look at the calendar |
| `recommended_by` | string | the rules and their version by which the app made the offer, or null where it made none. `takeapull/offers-1`: in front the next workout of the calendar, or else the one ridden last; beside it up to three of the open library, a shorter one of the same kind, one of the next easier kind and an easy day, each with less load or time |
| `candidate_workout_ids` | list | what the first screen offered when the ride began, the workout in front first, then the others from left to right. The first launch shows one workout, and then the list has only that one. A workout whose file was just opened in the window is no offer of the app: it stands in front, and the only offer beside it is the workout that would be in front without it. Then the list has only that one, and `front_reason` is about it. Whoever rides from the library was offered what the first screen had shown before |
| `chosen_rank` | int | position of the chosen workout in that list, from 1; null if it is not in it |
| `choice` | enum | where the rider took the workout from: `planned` (in front, because it was planned for that day), `front` (in front for another reason), `alternative` (beside it), `library` (found in the whole library, or named on the command line), `file` (a file of the rider's own, just opened in the window or named on the command line). A workout of the rider's own that was found in the library is `library`, also right after several files were opened, which leads there; and so is a file with the steps of an open-library workout, unless that workout was offered |
| `front_reason` | enum | why the first workout of the list was in front, whether it was chosen or not: `planned_today`, `planned_later` (nothing was planned for that day, this one for a later day), `last_ridden` (nothing was planned), `first_ride` (nor was anything ridden yet; on the simulator also the show ride, and what comes right after it) |
| `source` | enum | `native`, `import_fit`, `import_goldencheetah`, `goldencheetah_opendata`, `simulator`; `simulator` is a ride against the app's simulated trainer, kept for testing and never donated |
| `content_hash` (not yet) | hash | of the streams, to find the same activity donated twice |
| `quality_flags` | set | `power_spikes`, `power_flatline`, `hr_flatline`, `smoothed_power_suspected`, `clock_gaps`, `unreadable_rows`. The last marks a session closed after a crash with rows in its stream or its events that could not be read: those rows are missing from it, and its counts are made without them. `clock_gaps` marks one with a `clock_gap` event. The app sets no other flag today and does not look for what they stand for, so null does not mean that the data is clean |

The recommendation fields look early, and they are the ones that cannot be added later: a recommender learns from what was offered and declined, which is lost unless it is logged at the time.

A workout named on the command line was not offered. Its session has a `choice`, and `scheduled`, `recommended_by`, `candidate_workout_ids`, `chosen_rank` and `front_reason` are null. `planned_later` is also written when a workout was planned for that day and has already been ridden.

#### Schema versions

`schema_version` goes up with a release that adds or removes a recorded field or changes what one means. A session keeps the number it was recorded with, also when the app writes its file again.

| version | what changed |
|---|---|
| 0 | every session before the field was there; its `source_app_version` is always `0.1.0`. Two meanings changed within it, and no file says which it follows. Until 2026-12-10 `completed` was true also for a ride with skipped steps. Until 2026-12-24 `erg_on` was 1 for every second with a target, whether the trainer held it or not |
| 1 | New: `target_lead_s`, `schema_version`, the commit in `source_app_version`, `ftp_source`, `max_hr`, `trainer_hardware`, `hr_make`, `hr_model`, `hr_firmware`, `hr_hardware`, `choice`, `front_reason`, `power_readings`, the event `clock_gap` with its flag, and the file `rr.csv`. `scheduled`, `recommended_by`, `candidate_workout_ids`, `chosen_rank`, `trainer_make`, `trainer_model` and `trainer_firmware`, which were always null, are filled in. Changed: an `hr_bpm` of 0 is null, `control_protocol`, `power_source` and `cadence_source` are what was found, where they were the same three constants before, a `cadence_rpm` of 0 that nobody measured is null, `pedaling_s` counts from 10 W or 8 km/h where there is no cadence, and `erg_on` is 1 also in a step without a target while the trainer holds its lowest power. Until 2026-12-25 the app recorded a few sessions of this version without `power_readings` in the stream. In those nobody looked for a `clock_gap`, the first ride of a rider has no `front_reason` and names a second workout that was not shown, and a workout named on the command line of the desktop app has the `choice` `front` |

### survey_pre

Optional, at most five taps before the ride.

| field | type |
|---|---|
| `readiness`, `sleep_quality`, `soreness`, `stress`, `motivation` | 1–5 |
| `sleep_hours_band` | enum |
| `last_meal` | enum: `fasted`, `lt1h`, `1_3h`, `gt3h` |
| `caffeine` | bool |
| `illness` | enum: `none`, `recovering`, `sick` |

### survey_post

| field | type | notes |
|---|---|---|
| `rpe` | 1–10 | Borg CR10 without its 0, whole session: 1 is very easy, 10 all out |
| `rpe_answered_at`, `stop_reason_answered_at` | string | local only, never donated: when the rider gave the answer that stands, in UTC, RFC 3339, to the second. An effort can be given long after the ride, and what it is worth depends on that. Null without an answer, and for one given before 2026-12-24 |
| `reps_in_reserve` (not yet) | enum | "how many more work intervals could you have done": `0`, `1`, `2`, `3_plus` |
| `limiter` (not yet) | enum | `legs`, `breathing`, `both`, `neither` |
| `stop_reason` | enum | what ended the session early, or got in the way of one that was ridden to its end: `too_hard`, `off_day` (the same would have gone well on another day), `time`, `unwell`, `equipment`, `other`. The rider is asked only if the session ended early, unless every hard step had been held by then, or if a hard step was not held, or if the intensity was lower at the end than at the start; what a hard step is stands under "Sets held". `time` is offered only for a session that ended early. Null where nobody was asked or nobody answered; which of the two follows from the session. What limited the rider within the effort is `limiter` |
| `carbs_band` (not yet) | enum | grams per hour during the session: `0`, `lt30`, `30_60`, `60_90`, `gt90` |
| `fluid_band` (not yet) | enum | |

### stream

One row per second of a session, from its first second to its end. Rows go on through pauses, with `paused` set. Every column is nullable.

A reading column holds the mean of the readings that arrived in that second, rounded to what the column holds: whole watts and beats, a tenth of an rpm, a hundredth of a km/h. A mean that falls halfway between two such values goes to the even one, so that rounding does not lift the averages of a session. When no reading arrived, the column holds the last reading if that is at most 2 s old, and is null otherwise. `step_index`, `target_power_w` and `paused` describe the second as it began, and `erg_on` the whole of it.

| field | notes |
|---|---|
| `t_s` | seconds from session start |
| `step_index` | prescription step active at this second |
| `target_power_w` | what the workout asks of the trainer, in watts, after clamping: 60, 70, 80, 90 and 100 % of the planned target in the first five seconds of the session, half of it during a pause, and 60 to 100 % again in the five seconds after; null in a step without a power target. It is there whether or not the trainer holds it: also when the trainer refuses, and while it is lost, when the target is sent once it is back |
| `power_w` | primary power source |
| `power_readings` | how many readings of `power_w` arrived in this second. With 0, `power_w` is an earlier one that still stands, or null. It also shows how often the source sends |
| `power_trainer_w`, `power_meter_w` (not yet) | both, when a trainer and a separate power meter are connected |
| `hr_bpm`, `cadence_rpm`, `speed_kph` | `hr_bpm` is null while the sensor finds no pulse; many send 0 then. `cadence_rpm` is null where the trainer measures none. Some send 0 then: a cadence of 0 at 10 W or 8 km/h and more counts as none until the trainer has sent one above 0. After that it counts as none only once it has gone on for 120 readings at 10 W or more, about a minute, which is longer than a wheel runs down |
| `resistance_pct`, `grade_pct` (not yet) | commanded, in resistance and slope modes |
| `lr_balance_pct`, `torque_effectiveness_l/r`, `pedal_smoothness_l/r` (not yet) | when the power meter reports them |
| `core_temp_c`, `skin_temp_c` (not yet) | body-temperature sensors |
| `smo2_pct`, `thb` (not yet) | muscle-oxygen sensors |
| `respiration_rpm` (not yet) | |
| `altitude_rel_m`, `outdoor_grade_pct`, `temp_c` (not yet) | imported outdoor rides; altitude is relative to the start |
| `paused`, `erg_on` | state flags. `erg_on` is 1 when the trainer held a power target from the app through the whole second, during a pause too: it had confirmed one, and had not stopped, lost its link, given control to another app or told of a target 10 W or more away from it since. A trainer that rounds the target by less than that holds it. A trainer that accepts a target and quietly holds less cannot be told by `erg_on`, only by `power_w` against `target_power_w`. So the second in which it takes a target after a step without one has 0. While the app waits for the first pedal stroke, the trainer holds the lowest target it takes, 0 W if its range allows; that is in no row, and a trainer that has confirmed it holds a target from second 0 on. Second 0 has 0 when the trainer has not confirmed one by then. With `erg_on` 0 and a `target_power_w`, the rider had the target and the trainer did not hold it. With 1 and no `target_power_w`, the trainer held a target that the workout does not ask for: in a step without a power target a trainer gets its lowest resistance level, and one that takes no level gets its lowest power, 0 W if its range allows. Sessions recorded before this rule have 1 for every second with a target |

### rr_interval

Beat-to-beat intervals from the heart-rate strap, for HRV research. Separate consent scope.

| field | notes |
|---|---|
| `session_id`, `t_s` | the second in which the sensor's message arrived. The beats themselves are up to about a second older, and a sensor may send several of them late after its link was lost. After a crash the last row can be for a second that the stream does not have |
| `rr_1024` | the interval as the sensor sent it, in 1/1024 s, not in milliseconds; nothing is filtered or corrected |

In the order in which they arrived, the rows are the beats one after the other, except where the link was lost or the sensor missed one. The intervals of a pause are there too. Many sensors, optical ones above all, send none; their sessions have no rows. The app has been tried only with a simulated sensor that sends them.

### event

Everything the rider or the hardware did that is not a sample.

| field | notes |
|---|---|
| `session_id`, `t_s`, `type` | |
| `value_from`, `value_to`, `ref` | meaning depends on `type` |

Types: `pause`, `resume`, `intensity_change`, `step_skip`, `step_extend`, `erg_off`, `erg_on`, `mode_change`, `erg_stall`, `sensor_drop`, `sensor_reconnect`, `calibration`, `interval_rpe`, `stop`, `target_clamp`, `clock_gap`.

`t_s` is the session second in which the event happened. The types the app records so far:

| type | `value_from` | `value_to` | `ref` |
|---|---|---|---|
| `pause` | | | cause: `manual`, `no_pedaling` (3 s without pedalling; 8 s where the cadence stays at one figure above 0, but there is no power under a target of 40 W or more and the wheel has lost a twentieth of its speed; where a trainer still gives power at a cadence of 0, the pedals turn only if the wheel keeps its speed), `trainer_lost` |
| `resume` | length of the pause, s | | cause of the pause that ends |
| `intensity_change` | intensity scaling before, % | after, % | |
| `step_skip` | step left | step started; null after the last step | |
| `erg_off` | last power target, W | | |
| `erg_on` | | new power target, W | |
| `erg_stall` | power target, W | cadence when noticed, rpm | |
| `sensor_drop` | | | device: `trainer`, `heart_rate` |
| `sensor_reconnect` | length of the drop, s | | device |
| `stop` | | | end reason |
| `target_clamp` | target asked for, W | target sent, W | |
| `clock_gap` | seconds in which nothing was measured | how many of them have a `stream` row all the same | |

A sensor drops when its link is lost or when it sends nothing for 5 s while its link is up, and reconnects with its next reading. The drop begins when it is noticed, so that of a silent device is about 5 s shorter than its silence. A heart rate of 0 counts as nothing. A heart-rate sensor that is not around when the ride starts joins when it appears; until its first connection it has not dropped, so it records no `sensor_drop` and no `sensor_reconnect`, and its `hr_bpm` stays empty. A ride does not resume while the trainer's link is lost: whatever its cause, a pause lasts at least until the trainer is back, and the rider's resume is refused until then. A `resume` names the cause of the pause it ends, whether pedalling or the rider's command ended it: a pause made by hand ends by command, and also by pedalling once the pedals have stood still for 3 s in it. `erg_off` and `erg_on` say that the workout stops asking for a power target and asks for one again; whether the trainer held it is in the column `erg_on` of the stream. `erg_stall` is recorded when cadence stays above 0 and below 40 rpm for 3 seconds while the trainer holds a power target, and not again until cadence has been back above 60 rpm. The first 10 riding seconds after the start, after a resume and after the start of each step do not count towards it: the rider is still getting the legs going, or the trainer is settling on a new target. A stall that lasts beyond them is recorded 3 seconds after they end. A rider who only stops pedalling is recorded as a stall too, if the cadence takes 3 seconds from 40 rpm to 0; a `pause` with `no_pedaling` follows a few seconds later. `target_clamp` is recorded when a target outside the trainer's supported range, or above the app's safety cap, is replaced by the nearest allowed value; a run of clamped seconds is one event.

`clock_gap` says that the computer slept during the ride, for example because its lid was closed. The app looks at the time at least four times a second, on a clock that goes on during sleep and that nobody can set. If 10 s or more have passed since the last look, that is a gap. A computer that is only busy looks again sooner than that. A shorter sleep is not noticed. `t_s` is the second in which it fell asleep. On macOS and Linux the clock of the ride stands still meanwhile: the next row follows as if nothing had been, and `value_to` is 0. On Windows it goes on: the rows are there, with 0 `power_readings`, and most of them are a pause. Their `target_power_w` and `erg_on` say what the app would have done: it could tell the trainer nothing in that time. On every system `value_from` minus `value_to` is the time that is missing between this row and the next. A ride on the simulator has no such event. This has not been tried yet on a computer that really slept.

### derived (not authoritative)

Regenerated for every release by open code, with the code version recorded:

- session metrics: weighted power, intensity, load, work, averages and maxima, heart-rate decoupling, time in zones. They are computed over the `stream` rows outside pauses; a row with a missing value is skipped for that value, not counted as 0;
- per-step results: mean power, error against target, time inside the target band, mean power and mean target without the first seconds of the step, heart rate at the end of the step, cadence;
- mean-maximal power curve per session and per rider.

The metric names are neutral on purpose:

- **Weighted power** is the fourth root of the mean of the fourth power of the 30-second rolling average of power.
- **Intensity** is weighted power divided by FTP.
- **Load** is intensity squared, times the duration in hours, times 100.

These are the published formulas behind the metrics widely known as Normalized Power, Intensity Factor and Training Stress Score. Those names are claimed as trademarks by TrainingPeaks, so the schema does not use them.

All three work on a series of one power value per second. The 30-second rolling average exists from the 30th value on, so a series shorter than 30 seconds has no weighted power. The duration for load is the number of values. A value that is not a number counts as 0 W.

3-second power, used to judge how well a target was held, is the mean of `power_w` over a row and the two rows before it. A row that is paused or has no power is left out of that mean, not counted as 0 W, and when all three are left out there is no 3-second power. So it never reaches across a pause or a gap of three seconds or more. The number on the screen during a ride is the same, but begins anew with the first second of a step with another target.

Time in zones uses seven power zones with lower bounds at 55, 75, 90, 105, 120 and 150 % of FTP; a value on a boundary belongs to the zone above.

#### Session summary

One summary per session holds what the derived figures above are computed from, so that a history, an end-of-ride screen or a model never has to read a stream again. It is computed from the `stream` rows of the session and its `ftp_used_w`, and from nothing else: the app builds it one row at a time during the ride, stores it as `summary.json` beside the session's files, and makes it again from the stream when the file is missing or out of date. The same code gives the same summary either way.

Which rows count is the rule above. A paused row counts towards `elapsed_s` and nothing else; a row without a value is skipped for that value. Everything about power runs on one series, the *power series*: the `power_w` of the rows outside pauses that have one, in order. A window of the power curve or of weighted power therefore does not stop at a pause or a gap; it continues with the next value. A power below 0 W counts as 0 W, and readings above 5000 W, 255 bpm or 255 rpm count as those values.

| field | unit | notes |
|---|---|---|
| `version` | | version of the summary, now 3. It goes up when a field or a definition here changes, and stored summaries are then computed again |
| `sessions` | | how many sessions are in it: 1, or more once summaries are merged |
| `ftp_w` | W | the `ftp_used_w` that `load` is for. Null when it is not known, or when sessions ridden at different FTPs are merged |
| `elapsed_s` | s | rows, pauses included |
| `riding_s` | s | rows outside pauses |
| `power_s` | s | length of the power series |
| `work_j` | J | sum of the power series |
| `load` | | load for `ftp_w`, with `power_s` as the duration. Of merged sessions, the sum of their loads |
| `weighted` | | `windows`, the number of 30-second rolling averages of the power series, and `fourth_power_sum`, the sum of their fourth powers in W⁴. Weighted power is the fourth root of the second divided by the first |
| `power` | histogram | seconds at each whole watt |
| `heart_rate` | histogram | seconds at each beat per minute |
| `cadence` | histogram | seconds at each whole revolution per minute; `cadence_rpm` is rounded, a half to the even neighbour |
| `power_curve` | list | the mean-maximal power curve, as `[duration_s, joules]` pairs: the most work done in any window of that many values of the power series. Mean power is joules divided by the duration. The durations are fixed and roughly logarithmic: 1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 240, 300, 360, 480, 600, 720, 900, 1200, 1500, 1800, 2400, 2700, 3600, 5400, 7200, 10800, 14400, 18000 and 21600 s. A duration longer than the power series is left out |
| `steps` | list | the per-step results below. Of one session: empty in a merged summary |

A histogram is `first`, the lowest value seen, and `counts`, the seconds at `first`, `first + 1` and so on up to the highest value seen. It is exact, one bin per value as the stream records it, with nothing approximated. Averages and maxima of power, heart rate and cadence are read from the histograms.

**Time in zones is not stored.** It is read from the power histogram, for the FTP of the ride or any other, and for the zones above or any other zone model.

**Summaries merge.** Any number of them fold into one, in any order: a week, a training block, everything a rider has done. Histograms and the sums (`elapsed_s`, `riding_s`, `power_s`, `work_j`, `load`, both parts of `weighted`) add; the power curve keeps the best of each duration, so a window never reaches from one session into the next. Weighted power of a merged summary is that of all the rolling averages pooled.

Per-step results, one per step played, in order. A step begins with the first row that names it in `step_index` and ends before the first row of the next step, so a skipped step has a shorter result and a step skipped before its first second has none. A row without a `step_index` stays in the step before it, and a paused row in the step the workout stopped in.

| field | unit | notes |
|---|---|---|
| `step_index` | | the step |
| `start_s` | s | `t_s` of its first row |
| `elapsed_s` | s | its rows, pauses included |
| `riding_s` | s | its rows outside pauses |
| `target_w` | stat | the targets sent, `target_power_w`. Their mean is the target of the step as the trainer got it, after intensity scaling, easing and clamping |
| `power_w` | stat | power. Its mean is the mean power of the step |
| `settled_target_w` | stat | the targets again, over the rows that a step is judged by: outside pauses, with both a target and power, and without the first 5 seconds of the step and after a pause. A part between two pauses, or between a pause and the start or the end of the step, that has fewer than 10 seconds of riding is judged by its second half; of an odd number the second half is the longer one |
| `settled_power_w` | stat | power over those same rows |
| `error_w` | stat | the distance between 3-second power and the target of the same row, in watts, over the rows that have both. Its mean is the mean absolute error |
| `in_band_s` | s | of those rows, how many had 3-second power inside the target band: within 5 W or 5 % of the target, whichever is larger. Divided by the count of `error_w` it is the share of time inside the band |
| `hr_bpm` | stat | heart rate |
| `end_hr_bpm` | bpm | the last heart rate of the step |
| `cadence_rpm` | stat | cadence, as recorded, to a tenth |
| `speed_kph` | stat | speed |

A stat is `count`, `sum` and `max` over the values present in the rows outside pauses; the mean is the sum divided by the count.

The first 5 seconds of a step and after a pause are left out of the two settled values because the trainer needs them to reach its target: in short efforts far above the rest between them, the mean of the whole step misses the target even for a rider who follows the trainer all the way. How much is missing was measured for such efforts on the simulated trainer only, which is matched to a real trainer on steps of 50 W.

**Sets held** and minutes held are not stored. Sets are counted from the per-step results and the workout. A hard step is a step with the role `work` whose target is at or above the lower bound of the workout's kind; what is hard in a warm-up does not count. A set is all hard steps up to a rest of 2 minutes or more at 65 % of FTP or less. Where some of these rests are at least twice as long as the others, only the long ones divide, provided that the groups between them are all alike, with as many hard steps of the same lengths: twice 3, 2 and 1 minutes are two sets, and 20 minutes followed by three times 5 are four. A set is held when each of its hard steps was ridden to its end with a mean of `settled_power_w` that is at most 5 W or 5 %, whichever is larger, below the mean of `settled_target_w`. A second whose row cannot be read, between two that were ridden, counts as ridden there, and the means are those of the rows that are left. A workout with fewer than two sets answers in minutes instead, counted from the rows of the stream by the same rule: the riding is taken a minute at a time, and a minute is held when its mean power is at most 5 W or 5 %, whichever is larger, below its mean target. The first 5 seconds of a step and after a pause are not judged, or the first half of a part that is shorter than 10 seconds. More power than was asked for is no failure. That is not the sum of `in_band_s`, which counts single seconds on both sides of the target.

Heart-rate decoupling is not in the summary yet.

## Never collected

- names, emails, account or platform IDs;
- GPS positions, route names, activity titles, descriptions, any free text;
- device serial numbers, MAC addresses, BLE device names;
- exact birth date, real calendar dates;
- IP addresses — the intake must not log them.

## What is taken out, on the device

1. `athlete_id` is random and stored only on the device.
2. **Dates are shifted.** Each rider gets one random shift of a whole number of weeks. Weekday, hour of day and approximate season survive; the real date does not.
3. Weight, height and birth year are rounded or banded as listed above.
4. Imported activities are stripped of position, device identifiers and text before they enter the local donation queue.
5. The rider sees the exact payload before it is sent.

At release time, equipment models seen in fewer than a threshold number of riders are replaced with `other`.

**Residual risk, stated plainly.** A power trace is close to a fingerprint. Someone who already holds a rider's activities from another source, for example a public Strava profile, may be able to match them to rows here despite shifted dates. The random `athlete_id` then leads to all other rides of that rider, and to the coarse facts of the profile. So a donated ride has no name, no address, no position, no serial number and no real date in it, but it is not anonymous. And a published copy cannot be recalled. The consent text has to say all of this.

## Withdrawal

Published snapshots are public and CC0; they cannot be recalled. A rider can withdraw from all future snapshots. The request is signed with a key that never leaves the device, so nobody else can remove a rider's data.

## Formats

- **On device:** the app's local store, under `sessions/` in the platform data directory; sessions are recorded in the shape of this schema from the first version. Rides on the simulator are not kept there: the desktop app and `takeapull ride --sim` put them into a data directory of their own, unless another one is named, and none of them is ever donated. Until 2026-12-24 `takeapull ride --sim` wrote into the real one; `source` is `simulator` in such a session. Each session is a directory named after its UTC start time and the first characters of its id, such as `20261210T170000Z-1b4e28ba`, with three files, a fourth if there are beat-to-beat intervals, and one derived from them:
  - `session.json`: the `session` row, with its `setup` fields under `setup` and the prescription (`workout` with its `workout_step` rows) under `workout`. Written when the session starts, with the end fields null, and written again when it ends.
  - `stream.csv`: the `stream` rows, one per second, with a header naming the columns. Missing values are empty fields; `paused` and `erg_on` are `1` or `0`. A line is appended every second.
  - `events.jsonl`: one `event` per line as a JSON object, without `session_id`. A line is appended as the event happens.
  - `rr.csv`, only if a heart-rate sensor has sent beat-to-beat intervals: a header line `t_s,rr_1024` and one row per message, with its `rr_interval` values in one field and spaces between them, such as `12,411 415 409`. The file is made with the first of them. An hour takes about 50 kB.
  - `summary.json`: the session summary described under "derived", as one JSON object on one line. Written when the session ends, and for a session cut off, when the app closes it, from the rows that could be read. It is a copy of what `stream.csv` says and never the only copy of anything: when it is missing (a session recorded by an earlier version), has another `version`, or does not match the rows and the FTP of its session, it is made again from `stream.csv` the next time it is asked for. It is a few kilobytes: 3 to 9 kB for a one-hour ride, more with more steps and a wider spread of power. `takeapull sessions` reads it and `session.json`, not the stream.

  What a failure can cost. Every row and event is handed to the operating system as it is written, so a crash of the app loses at most the second in progress. The stream, the events and the intervals are synced to the disk every 30 seconds, at each pause and at the end, so a power cut or a crash of the whole system loses at most the last 30 seconds. `session.json` is replaced in one step and synced both times it is written, and so is `summary.json`; losing the summary loses nothing, because the stream gives it again. A row or an event that cannot be written, as on a full disk, is missing from its file, so the `t_s` of a stream can have gaps; what the failed write left of its line is cut off before the next line. A line that still cannot be read is left out by whatever reads the file, and `takeapull sessions` and `takeapull export` say how many were.

  The files are written beside the ride: neither the ride nor the release of the trainer waits for the disk. A slow disk delays the files and changes nothing in them. One that has not answered 10 seconds after the end is given up, and the next start closes the session like one that was cut off.

  A `.lock` file is made in the session directory when the session starts and removed when it ends. The recorder holds it locked, which keeps another copy of the app from closing a session that is being recorded. A session that still has its lock file and no `end_reason` when the app starts again was cut off. The app finds such sessions by the lock file, without opening any file of a finished session; it also reads the `session.json` of the newest session when that one has lost its lock file. A session cut off is closed from its stream and its events, with `end_reason = app_closed` or the reason of a `stop` event already written, and a `stop` event is added. A last line cut short by the crash is removed, and nothing else is. A whole line that cannot be read stays where it is, with every line after it; it is left out of the session's counts and of whatever is read from the files later, and the session gets the quality flag `unreadable_rows`. `takeapull sessions` marks such a session.

  A session can be in two directories: the desktop app and `takeapull ride` write a ride whose files broke once more, into a new directory with the same name and a number after it, and remove the first one only after that. If a crash comes in between, the directory with more readable rows is the session. The other one is not closed, listed, exported or counted, and it is not removed either. Two directories are the same session only if the `session_id` in both is the same.

  A ride needs 60 seconds of riding, pauses left out, to be kept by the desktop app. When a shorter one ends in its window, the app removes the session directory. It removes nothing else: at its start it closes a session that was cut off if it has 60 seconds of riding, and leaves a shorter one exactly as it is. It shows no session that is shorter, whoever recorded it. The command line, a test bench, closes, keeps and lists every session.

  A later version of the app may write more than this one knows. What is unknown stays in the file: `session.json`, `settings.json`, `schedule.json` and `survey_post.json` get only the fields that have changed, and one of them that cannot be read is not written. A value that is not among those of its enumeration does not make a file unreadable: it is read as one that this version does not know, and is written again as it was. So a later version may add fields and values, but must not change the type of a field that is there. A `summary.json` with a higher `version` is left as it is.

  `takeapull export`, or `ride --fit`, adds `activity.fit`: the session as a FIT activity file for other apps, made from these files and never read back. For a session with `source = simulator` it is `activity-simulated.fit`, and the file says inside that nobody rode it, see [FIT files](fit.md#rides-that-nobody-rode). Its records come from `stream`, outside pauses; it has one lap per workout step played, from `step_index`, so a skipped step has a shorter lap; and the timer stops for each pause, over the rows marked `paused`. The beat-to-beat intervals follow the record of their second as `hrv` messages, in milliseconds.

  Two more files may lie in a session directory. `survey_post.json` holds the `survey_post` row as far as it was answered, today `rpe` and `stop_reason`, each with the time of the answer; the rider can change it at any time, so it is not part of `session.json`, whose `tier` stays as it was recorded. `copy.json` holds the name of the session's FIT file in the folder `Rides/` beside `sessions/`: a copy that the rider can find, such as `2026-12-23 Threshold 3x9 min.fit`, or `2026-12-23 Simulated Threshold 3x9 min.fit` for a ride on the simulator, never read back. The window makes the note when a ride begins, without a name, so a file that could not be written before the app was gone is made at its next start. The note is local only and never donated, also because the name in it may be that of a workout from a file of the rider's own. With it the app can say that the file is gone; the session is complete without it.

  Beside `sessions/`, `schedule.json` holds the rider's calendar of what is planned: for each day the `workout_id` and the library key of one workout. It is local only and never donated. A session says only whether its workout was planned for that day (`scheduled`, `front_reason`).

  Beside `sessions/`, `settings.json` holds the rider's settings: FTP, maximum heart rate, and the remembered trainer and heart-rate sensor with their Bluetooth ids and names. With the trainer it says whether that one has passed the check of the app, at least in part (`passed_check`), so that the app does not go on offering it; nothing else of a check is kept, and no session says it. The name is what finds a device again when it comes back under a new id, and the new id then replaces the old one. The desktop app keeps its own choices there too: which of the two riders is drawn, whether tones mark the steps, whether it moves less, whether it looks for new versions, whether it fills the screen, the size and place of its window, and whether its title has been shown. It is local only and never donated. Three things of it enter a session: the FTP a ride is scaled from as `ftp_used_w`, whether that is still the guess of the app as `ftp_source`, and the maximum heart rate as `max_hr`.

  Beside `sessions/`, the empty file `app.lock` is held locked by the desktop app that uses the folder, so that there is one at a time.

  Beside `sessions/`, `doubt.json` holds the Bluetooth ids of trainers that have a load of the app (`held`), or have not confirmed that they let go, with the times of that. It is there only as long as somebody has to know, is never donated and never copied into a session. `doubt.lock` is empty, and locked by a program that has a load.
- **Donation bundle:** one self-contained file per session plus the rider's profile snapshots.
- **Public release:** Parquet tables partitioned by rider, a dataset card, checksums. Snapshots are dated and immutable. The schema is versioned separately from the snapshots.

## Compatibility

- **GoldenCheetah OpenData.** A loader maps its per-activity files to `session` and `stream` with `source = goldencheetah_opendata`. Prescription and survey fields stay null. This gives models a large unlabelled base next to the labelled donations.
- **GoldenCheetah activity files and FIT.** Importers feed the `history` tier. An importer does not take a FIT file that the app wrote for a ride on the simulator, and says why: `source = simulator` would be lost on the way, and a ride that nobody rode could be donated. [How such a file is known](fit.md#rides-that-nobody-rode).
- Field names follow FIT where FIT has a name for the same thing.

## Open issues

- Width of the date shift, and whether shifting is worth the loss of exact season.
- Outdoor rides in the `history` tier: they matter for FTP estimation, and relative altitude can still identify a route.
- Whether to offer a raw BLE notification log as an extra tier for hardware research.
- Minimum donor age and how it is confirmed.
- Menstrual cycle and medication affect heart rate and performance. Both are excluded for now as too sensitive.
- Threshold for replacing rare equipment models.
- Planned intensity and load of a workout with targets in watts depend on the rider's FTP, so one `workout` row cannot hold a value that fits every rider.
- Intake design: see [plan.md](plan.md).
