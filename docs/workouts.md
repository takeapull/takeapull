# Workouts

This document describes the open library of Take a Pull: how its workouts are sorted into zones and shapes, how they are named, what their level means and how it is computed, and how the library is generated.

The open library is the workouts in [`workouts/library/`](../workouts/library/), generated from tables of parameters. They are plain `.zwo` files under CC0, they are built into the app, and a session records them with origin `open_library` and the workout's name. The library holds 232 workouts in eight zones, from 30 minutes to 3 hours.

## Zones

Every workout has a category, which the library calls its zone. Each zone has a two-letter code, used on the command line.

| code | zone | work done at | floor |
|---|---|---|---|
| RC | recovery | below 55 % of FTP | – |
| EN | endurance | 55 to 75 % | 55 % |
| TP | tempo | 75 to 90 % | 75 % |
| SW | sweet spot | about 88 to 94 % | 88 % |
| TH | threshold | about 90 to 105 % | 90 % |
| VO | VO2 max | 105 to 120 % | 105 % |
| AN | anaerobic | 120 to 150 % | 120 % |
| SP | sprint | above 150 % | 150 % |

The floor is the power a zone's work is done at or above. It is used only to explain a level: `takeapull workout show` says how long a workout spends at or above its zone's floor. The floors are the lower bounds of the power zones in `crates/core/src/zones.rs` where a zone matches one, and 88 % for sweet spot, its commonly given lower edge.

## Shapes

A shape says in one word what the work of a workout looks like.

| shape | what it is |
|---|---|
| HOLD | one steady effort |
| PULL | square intervals with rests between them |
| DELTA | over-unders: a few percent below and above the target, in turn |
| WAVE | soft waves of power, without rests |
| STEP | a stepped ladder in each effort, or unequal efforts, such as shorter ones while the power rises |
| RISE | a slow rise, in one block or several |
| KICK | short bursts on a steady base |
| SWITCH | short on and off efforts, such as 30/30 or 40/20 |
| IDLE | recovery |
| LAUNCH | a hard start, then a hold |
| FLOAT | efforts with floats between them: riding at 55 % of FTP or more instead of a rest, 80 to 88 % in VO2 max and 60 to 70 % in anaerobic |
| MIX | two shapes in one workout |

## Names, keys and titles

A generated workout has three names, for three uses.

- **The stored name**, the `<name>` of the file, is the zone, the shape and the structure: `Threshold Delta 3 × 9`. It does not hold the level, because the level depends on the formula and the formula will change. A session records this name.
- **The key**, the file's name without `.zwo`, is `<zone>-<shape>-<minutes>-<structure>` in lower case: `th-delta-60-3x9`. It is unique in the library, a rider types it to pick a workout, and the app reads the workout's shape from it. In the structure, ` × ` becomes `x` and any other run of characters that are not letters or digits becomes `-`: `2 × 12 + 6` is `2x12-6`.
- **The title**, which a rider sees on a screen, is composed when it is shown: the zone and the structure, `Threshold 3 × 9 min` or `VO2 max 4 × 3 + 2 × 8 × 30/30`. The shape is left out. The screen has a word for it beside the name where the structure does not say it, such as `Rising` or `Over-under`. ` min` is added when no part of the structure is in seconds, and seconds have a space: `Sprint 8 × 20 s`. Recovery and endurance in one piece are called by their whole length, warm-up and cool-down included: `Endurance 60 min`, from two hours on `Endurance 2 h` and `Endurance 2:30 h`. Harder work in one piece counts it: `Tempo 1 × 25 min`. Some workouts share a title; their line, minutes and load tell them apart. An imported workout keeps its own name.

The command line shows more: zone code, level with one decimal and shape, `TH 6.6 DELTA`, with the duration `60:00` and the structure `3 × 9` beside it.

The structure counts the main set in minutes: `3 × 9` is three efforts of 9 minutes, `15-10-6` three efforts of unequal length, `2 × 3-2-1` that ladder twice, `20 + 3 × 5` one effort of 20 minutes and then three of 5, `45` one block of 45 minutes. A number with `s` is in seconds: `6 × 30s` is six efforts of 30 seconds. For waves it counts waves, `6 × 7` being six waves of 7 minutes, and for kicks in endurance and sprint it counts the bursts, `5 × 20s + 6 × 30s` being five bursts of 20 seconds and then six of 30. A SWITCH counts sets, efforts and seconds on and off: `3 × 6 × 20/40` is three sets of six efforts of 20 seconds with 40 seconds easy between them. A FLOAT counts sets, efforts and their length: `3 × 4 × 2` is three sets of four 2-minute efforts with floats between them. For recovery the structure is the minutes of easy riding between warm-up and cool-down.

## Level and load

**Load** says what a workout costs: its weighted power over FTP, squared, times its hours, times 100. It is the same measure for every workout and adds up over a week.

**Level** says how hard a workout is to finish, compared with the other workouts of its zone. It runs from 1.0 to about 10 and is shown with one decimal. Each zone has its own scale, the same for every duration, so a 60-minute and a 90-minute threshold workout can be compared, but a threshold 6 and an endurance 6 cannot.

The two differ because load counts work and the level counts how close a workout takes a rider to their limit. At equal load, forty minutes in one piece are harder than four tens with rests between them, and a workout with surges above FTP is harder than a steady one. In the pilot, `th-step-60-15-10-6` and `th-delta-60-2x16` have nearly the same load, 71 and 74, but levels 6.1 and 7.8.

The level is computed from the steps every time it is needed: in `crates/core`, by `Workout::level`. It is never stored in a workout file, a session or Watt Commons. The formula has a version, `level/v1`, which `takeapull workout show` prints; a change that moves any level needs a new one. (The athlete field `level` in `docs/dataset.md` is the rider's own experience and has nothing to do with this.)

### The model behind level/v1

A reference rider rides the workout second by second and holds every target exactly. Power `p` is a share of FTP. Three kinds of fatigue are followed, each as a share of the rider's limit:

- **Reserve used.** A fast reserve, the W′ of the critical-power model, drains above FTP and refills below it. 1.0 is an empty reserve.
- **Lasting fatigue** builds with any riding above recovery pace and does not clear within a workout. 1.0 is what an hour at FTP leaves.
- **Strain** is the extra fatigue of riding harder than endurance pace. It builds above 75 % of FTP and clears below it, the faster the easier the riding.

Lasting fatigue and strain together are the slow fatigue. Its rate is `0.9 p^7 + 0.1 p` an hour, which is 1 an hour at FTP. Above FTP it grows as at FTP, because the extra is the reserve's. Riding at or below 55 % adds none. Of what riding above 75 % costs beyond riding at 75 %, 80 % is strain; the rest, and everything below 75 %, is lasting.

The workout's **demand** is the highest sum of the three over the workout: how close the reference rider comes to the limit, at the hardest moment. The level places the demand on the zone's scale. Each zone has an entry workout, which is level 1, and a top workout, which is level 10. Between them the level is logarithmic, so one level is the same relative step in demand anywhere on the scale:

```
level = 1 + 9 × ln(demand / entry demand) / ln(top demand / entry demand)
```

A workout easier than the entry workout is level 1.0. There is no ceiling: a workout harder than the top one is above 10.

`takeapull workout show` explains a level with the parts it comes from: the time at or above the zone's floor, the longest block there, the time above FTP, the moment of highest demand with each kind of fatigue at that moment, and the peak of strain and of reserve used.

### Parameters

Every parameter below is judgement, written down with its reason. None is fitted to data: there are no data yet. Watt Commons is meant to provide them, and the parameters, the form of the model or both will change when it does.

| parameter | value | where it comes from |
|---|---|---|
| reserve | 75 s at FTP | 18.75 kJ for a rider with an FTP of 250 W, in the middle of the 15 to 25 kJ usually reported for trained riders. It drains by `(p − 1) / 75` a second above FTP and refills by `(1 − p) / 75` of what is used a second below it: at 50 % of FTP, a time constant of 150 s. |
| slow-fatigue exponent | 7 | With the base share, `1 / rate` is how long the reference rider could hold a power: 1 hour at FTP, 1.4 at 95 %, 1.9 at 90 %, 2.7 at 85 %, 5.1 at 75 %, 9.2 at 65 %. Those durations are judgement for a trained rider. |
| base share | 0.1 | The part of the rate that grows in proportion to power, so long easy riding still costs something. |
| recovery ceiling | 55 % | The top of power zone 1. Riding at or below it adds no slow fatigue, so a longer or easier rest never makes a workout harder. |
| endurance ceiling | 75 % | The top of power zone 2. Strain is what riding above it costs beyond riding at it, and it clears only below it. |
| strain share | 0.8 | Most of what makes the end of a long threshold effort hard is gone after a few minutes of easy spinning, but not all of it. |
| strain clearing | 75 | Below the endurance ceiling, strain clears by `(0.75 − p) / 75` of itself a second: at 50 % a time constant of 300 s, so 5 minutes of easy spinning clear about two thirds; at 65 %, 750 s. |

The anchors, also judgement: a first workout of the zone for a rider new to it, and the hardest a well-trained rider would do. Except for endurance, each has a 10-minute warm-up from 50 to 75 %, rests at 50 % and a 5-minute cool-down from 60 to 45 %.

| zone | entry, level 1 | top, level 10 | demand × per level |
|---|---|---|---|
| endurance | 30 min at 60 % | 5 h at 72 % | 1.39 |
| tempo | 2 × 10 min at 78 %, 5 min rests | 3 × 50 min at 86 %, 5 min rests | 1.27 |
| sweet spot | 3 × 6 min at 88 %, 4 min rests | 3 × 35 min at 92 %, 5 min rests | 1.23 |
| threshold | 3 × 5 min at 95 %, 5 min rests | 2 × 30 min at 100 %, 5 min rest | 1.21 |
| VO2 max | 4 × 2 min at 110 %, 3 min rests | 6 × 5 min at 118 %, 3 min rests | 1.17 |
| anaerobic | 4 × 30 s at 140 %, 4 min rests | 10 × 60 s at 150 %, 2 min 30 s rests | 1.13 |
| sprint | 4 × 10 s at 180 %, 4 min rests | 16 × 15 s at 220 %, 2 min rests | 1.13 |

The anaerobic and sprint anchors are the roughest of all, starting values to be checked on real rides. The model knows little of short efforts beyond the reserve, so a level step there is a small step in demand, and the sprint anchors use bursts of 10 and 15 seconds that no workout of the library has: they set the scale, they are not workouts. With bursts of at least 20 seconds, the gentlest sprint workout of the library is level 2.4.

Recovery has no level on purpose: how hard a recovery ride is, is not its point. On the command line it is `RC IDLE`, with no number. Mixed workouts, tests and free rides have no level either: `Workout::level` returns nothing for them. A workout with targets in watts needs an FTP for a level, as it does for a load. A second without a power target counts as 0 W, as in the planned load. Cadence targets do not change the level.

### What the tests hold it to

`crates/core/src/workout/level.rs` tests these properties:

- More power, more repeats, or longer intervals at the same power never lower the level. Longer or easier rests never raise it, where a rest is riding at or below 55 % of FTP.
- At equal total work and power, fewer and longer intervals are not easier than more and shorter ones with the same rests in the recovery zone.
- Threshold, all at 95 %: 2 × 20 is above 3 × 12, and 3 × 20 above 2 × 20. 4 × 8 at 102 % with 5-minute rests is within 1.0 of 2 × 20 at 95 %; today it is 0.9 above. The gap comes from the reserve alone, since 2 × 20 at 95 % never goes above FTP: with the reserve's weight halved, 4 × 8 would be 0.05 above; with no reserve, 1.0 below. The test holds for any weight between.
- Endurance: 90 minutes is above 60 minutes at the same power, and 60 minutes at 73 % above 60 minutes at 65 %.
- Each zone's entry and top anchors are exactly level 1 and level 10.

### Known limits

- Riding above 55 % is riding, not rest, even between efforts. With rests at 60 % or more, more and shorter efforts can be harder than fewer and longer ones, because the extra rests add lasting fatigue.
- Short efforts above FTP weigh a lot through the reserve, all the more when the riding around them is close to FTP, where the reserve hardly refills. A 40-second start at 120 % uses a tenth of the reserve, which counts as much as six minutes at FTP, and over the 6 minutes at 99 % that follow it hardly comes back.
- The level is the hardest moment of one reference rider. Riders differ in their reserve and in how fast they recover, and the same workout ranks differently for each of them.
- The level knows nothing of cadence, of the time a trainer takes to reach a target, or of heat and fuelling.

## How the library is generated

The generated workouts come from a program in the repository, [`crates/formats/examples/library/`](../crates/formats/examples/library/):

- `parts.rs` holds the small language the tables are written in: the warm-ups (one ramp; steps; a ramp with short spin-ups by cadence; a ramp with short openers), the parts of a main set (holds, ramps, spins, rests, repeats, sets) and the cool-down, which fills the workout to its length and ends at 45 % of FTP.
- One module per zone, `rc.rs`, `en.rs`, `tp.rs`, `sw.rs`, `th.rs`, `vo.rs`, `an.rs` and `sp.rs`, holds one table for each of the zone's shapes. A row is a workout: its length, its structure, its warm-up, its main set, its description, and whether it is a benchmark.
- `families.rs` gathers the zones' tables.
- `zwo.rs` writes a workout as a `.zwo` file: the CC0 header, the stored name, a one-sentence description, the category, the benchmark tag if any, and the steps.
- `main.rs` lists the workouts with their level and load, and with `--write` writes them to `workouts/library/`, replacing what is there.

```
cargo run -p takeapull-formats --example library             # list
cargo run -p takeapull-formats --example library -- --write  # write the files
```

The output depends only on the tables, so the same tables always give the same files. The store's build script lists the files of `workouts/library` when the app is built, so a new file needs no change to the code.

### What the library holds

The number of workouts in each zone and length, with the lowest and the highest level among them:

| zone | 30 min | 45 min | 60 min | 75 min | 90 min | 2 h | 2 h 30 | 3 h | all |
|---|---|---|---|---|---|---|---|---|---|
| RC | 1 | 1 | 2 | | | | | | 4 |
| EN | | 5 (2.3–3.8) | 10 (3.0–5.3) | 5 (4.3–6.1) | 6 (4.9–6.5) | 6 (5.7–8.2) | 6 (6.3–8.4) | 5 (6.7–8.7) | 43 |
| TP | 1 (1.0) | 7 (1.1–3.9) | 7 (2.6–5.5) | 6 (3.9–6.1) | 6 (4.4–6.6) | 6 (6.3–8.2) | | | 33 |
| SW | | 8 (1.0–5.0) | 8 (3.1–6.8) | 7 (4.1–7.1) | 7 (5.4–8.3) | | | | 30 |
| TH | | 15 (1.3–8.3) | 15 (3.0–9.1) | 12 (4.7–9.8) | 9 (6.3–9.8) | | | | 51 |
| VO | | 15 (1.0–7.7) | 16 (1.0–8.8) | 11 (2.7–9.2) | | | | | 42 |
| AN | | 10 (1.0–9.1) | 10 (1.7–9.1) | | | | | | 20 |
| SP | | 5 (2.4–9.3) | 4 (2.7–9.4) | | | | | | 9 |

A longer workout of a zone starts higher, because the same work done for longer costs more, and the long cells of tempo and sweet spot are narrow: those zones' levels sit close together over an hour and more. Those cells hold fewer workouts rather than near-copies of each other. The shapes, of 232: PULL 43, KICK 36, RISE 26, WAVE 21, STEP 19, LAUNCH 19, MIX 16, SWITCH 14, DELTA 13, FLOAT 13, HOLD 8, IDLE 4.

`tp-pull-30-3x4` is the workout that the desktop app offers before the first ride: three short efforts at 80 % in half an hour. The app knows it by its key.

The 22 workouts of the pilot, the hour of endurance and of threshold generated first, are unchanged.

### Benchmarks

Six workouts are benchmarks: plain, steady to pace, of middle level and an hour long, one per zone from endurance to anaerobic. They are meant to be repeated at the same power every few weeks, so that heart rate and feel can be compared. Each file carries the tag `benchmark`, and `takeapull workout list` and `workout show` mark them. There is no comparison feature yet.

| key | on the command line | structure |
|---|---|---|
| `en-hold-60-50` | EN 5.1 HOLD | 50 minutes at 74 % |
| `tp-pull-60-2x20` | TP 4.9 PULL | 2 × 20 minutes at 85 % |
| `sw-pull-60-2x18` | SW 5.0 PULL | 2 × 18 minutes at 90 % |
| `th-pull-60-2x15` | TH 5.4 PULL | 2 × 15 minutes at 96 % |
| `vo-pull-60-6x3` | VO 5.7 PULL | 6 × 3 minutes at 114 % |
| `an-pull-60-8x1` | AN 5.4 PULL | 8 × 1 minute at 130 % |

### The watt cap

`takeapull ride` refuses a workout whose highest target, at the rider's FTP, is above `--max-watts`, 400 W by default. The cap stays where it is; a rider with a high FTP raises it for the ride. The highest target of each zone, and the FTP from which the cap refuses the hardest workout of the zone:

| zone | highest target | refused from FTP |
|---|---|---|
| EN | 108 % (a kick) | 371 W |
| TP | 106 % (a kick) | 378 W |
| SW, TH | 122 % (a launch) | 329 W |
| VO | 130 % | 309 W |
| AN | 145 % | 277 W |
| SP | 180 % | 223 W |

Anaerobic targets never go above 150 % of FTP, which the cap refuses from an FTP of 267 W. Sprint targets go up to 180 %, so a rider with an FTP of 223 W or more has to raise the cap for the hardest sprint workouts. The simulator rides in the tests use an FTP of 200 W, under the cap for every workout.

### Rules the generated workouts keep

- Every target is a whole percent of FTP, and every length is a whole number of seconds, readable in minutes.
- Warm-ups are calm, at most 75 % of FTP, but for short openers: at most 30 seconds at no more than 110 %. A quarter or more of the VO2 max and anaerobic warm-ups have them.
- A trainer in ERG mode takes 1 to 7 seconds to reach a new target, so every effort above FTP lasts at least 20 seconds and hard starts stay at or below 125 %. Anaerobic targets stay at or below 150 %, sprint bursts between 150 and 180 %.
- A SWITCH runs 30/30, 40/20 or 20/40 seconds. There is no 30/15: on a trainer that may take up to 7 seconds to settle, 15 seconds easy would be half spent reaching the easy target.
- Apart from HOLD, something changes in an endurance workout every 5 to 10 minutes: a wave, a cadence block or a short seated acceleration.
- A workout of 90 minutes or more has an arc: the second half of its main set is not the first again. Nothing repeats more than six times in a row. A few plain HOLD rides stay plain.
- In VO2 max and anaerobic, long sets have longer rests between them. At least a fifth of the tempo, sweet-spot, threshold and VO2 max workouts end on their strongest effort.
- Each description is one calm, technical sentence on what the workout is for, and no two are the same once their numbers are taken out. There are no text events.
- The workouts are original. No workout or name is taken from TrainerRoad, Zwift or any other library; the patterns are generic and the numbers are our own.

### What the tests check

`crates/formats/tests/library_workouts.rs` regenerates the library in memory and fails if a file differs. For every file it checks that the key, the category, the duration, the name and the steps agree: the zone in the key is the category, the minutes are the duration, the name's structure spells the key's, the steps have the shape the key names, and the structure counts what it says. It checks that each workout's planned intensity, its weighted power over FTP warm-up and cool-down included, is plausible for its zone: from 0.40 to 0.55 in recovery, 0.55 to 0.78 in endurance, 0.65 to 0.85 in tempo, 0.70 to 0.90 in sweet spot, 0.75 to 0.95 in threshold, 0.70 to 0.95 in VO2 max, 0.60 to 0.95 in anaerobic and 0.55 to 0.85 in sprint. It also checks the rules above, and that no two workouts are the same ride under two names:

- Every zone has the lengths it is planned with, and nothing else. In a zone and a length, at most two workouts share a whole level; the two cells of the pilot came before this rule. PULL is at most a fifth of the library.
- Two workouts of the same zone, shape and length are at least 0.7 apart in level, as shown, or plainly different in structure: another count of numbers, or a number at least a fifth away from its counterpart.
- Two workouts of the same zone and length differ in their power, second by second, by at least 2 % of FTP on average. Trainers and power meters claim about ±2 %, so two plans closer than that are one ride to the rider. The closest pair today is 2.01 % apart: `en-hold-60-45` and `en-kick-60-8x30s`.
- A longer workout of a zone and shape is never a shorter one with a longer warm-up or cool-down: their main sets differ.
- There are six benchmarks, one in each zone from endurance to anaerobic, all an hour long.

`crates/store/tests/library.rs` checks that every file is built into the app, and `crates/cli/tests/library_rides.rs` rides them to the end on the simulator: a sample of every zone and shape in the usual test run, and the whole library in CI or with `cargo test -p takeapull-cli --test library_rides -- --ignored`.

`takeapull workout list` shows the open library with the rider's imported workouts, sorted by zone, then level, then load; `takeapull workout show <key>` shows one step by step, with why its level is what it is.
