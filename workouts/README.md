# Workouts

The open library of Take a Pull: original structured workouts, written for this project, as plain `.zwo` files that any app reading that format can use.

[`library/`](library/) holds 232 workouts generated from tables of parameters by [`crates/formats/examples/library/`](../crates/formats/examples/library/), in eight zones from recovery to sprint and from 30 minutes to 3 hours.

[`simulator/`](simulator/) holds one more, written by hand: what the desktop app rides first on its simulator, to show in five minutes what a ride looks like. It is not part of the library, and the app lists it only on the simulator. [`docs/design.md`](../docs/design.md#the-show-ride) says why it is as it is.

Take a Pull builds the library into the app: `takeapull workout list` shows them, `takeapull workout show <key>` shows one, `takeapull ride <key>` rides one, and a session records them with origin `open_library` and their name. A rider's own files are imported with `takeapull workout import` and keep the origin of their format.

Every target is a share of the rider's FTP, so the workouts scale to any rider. Each file has a name, a one-sentence description and a category, and no text events.

Zones, shapes, names, keys and titles, the level and how it differs from load, how the library is generated, what it holds and the rules it keeps are described in [`docs/workouts.md`](../docs/workouts.md). In short: a workout's title is composed when it is shown. On a screen it is made from the zone and the structure, `Threshold 3 × 9 min`; the command line shows the zone, the level and the shape, `TH 6.6 DELTA`. The level is computed from the steps and is never stored, so it is not in the files.

## What the library holds

| zone | workouts | lengths | levels |
|---|---|---|---|
| recovery (RC) | 4 | 30 to 60 min | none, on purpose |
| endurance (EN) | 43 | 45 min to 3 h | 2.3 to 8.7 |
| tempo (TP) | 33 | 30 min to 2 h | 1.0 to 8.2 |
| sweet spot (SW) | 30 | 45 to 90 min | 1.0 to 8.3 |
| threshold (TH) | 51 | 45 to 90 min | 1.3 to 9.8 |
| VO2 max (VO) | 42 | 45 to 75 min | 1.0 to 9.2 |
| anaerobic (AN) | 20 | 45 and 60 min | 1.0 to 9.1 |
| sprint (SP) | 9 | 45 and 60 min | 2.4 to 9.4 |

Six of them are benchmarks, plain one-hour workouts of middle level meant to be repeated at the same power, one per zone from endurance to anaerobic: `en-hold-60-50`, `tp-pull-60-2x20`, `sw-pull-60-2x18`, `th-pull-60-2x15`, `vo-pull-60-6x3` and `an-pull-60-8x1`. Their files carry the tag `benchmark`.

The hardest sprint workouts go up to 180 % of FTP. `takeapull ride` refuses a workout whose highest target is above `--max-watts`, 400 W by default, so a rider with an FTP of 223 W or more raises that cap for them; anaerobic workouts reach it from an FTP of 277 W. The numbers for every zone are in `docs/workouts.md`.

The files in `library/` are written by the generator and must not be edited by hand: change the tables in the zone modules of `crates/formats/examples/library/` (`en.rs`, `th.rs` and so on) and run

```
cargo run -p takeapull-formats --example library -- --write
```

`crates/formats/tests/library_workouts.rs` fails when a file differs from what the tables give, checks that each file's key, category, duration, name and steps agree and that its planned intensity fits its zone, and checks that the library fills its grid without near-duplicates. `crates/cli/tests/library_rides.rs` rides them to the end on the simulator: a sample in the usual test run, all of them in CI. New files are built into the app without a change to the code.

## License

These workouts are dedicated to the public domain under the [CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/) dedication. To the extent possible under law, the Take a Pull contributors have waived all copyright and related rights in them. You can copy, change, share and ship them, including commercially, without asking.

Legal text: <https://creativecommons.org/publicdomain/zero/1.0/legalcode>
