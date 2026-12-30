# Working on the code

For somebody who has a first build from [building.md](building.md) and wants to change something today. How to agree on a change, and under which licence you give it, is in [CONTRIBUTING.md](../CONTRIBUTING.md#code).

If you built with `cargo install`, you have the programs and not the source. Fetch it with `git clone` as in step 3 of the [section for macOS](building.md#macos-142-or-later), but without `--depth 1`: with it you get only one branch, and the answer to your issue may name another one. All commands here are for the folder of the source.

## Run it without a trainer

The window, with a simulated trainer and a simulated heart-rate sensor:

```sh
cargo run -p takeapull-gui -- --simulator --data target/try
```

A ride of an hour on the command line, in about a minute, and then the list of what was ridden:

```sh
cargo run -p takeapull-cli -- ride th-delta-60-3x9 --sim --speed 60 --ftp 200 --data-dir target/try
cargo run -p takeapull-cli -- sessions --data-dir target/try
```

The window finds this ride as well, because both use the same folder.

`target/try` is a data folder of its own. Your own rides and settings stay as they are, Git ignores the folder, and you can delete it at any time. In such a folder the app opens in a window until you choose full screen there; with `--full-screen` it opens as for somebody who has just installed it. Leave out `--simulator` or `--sim`, and the programs look for real devices.

A picture of a screen, without a window: here second 1943 of a made-up ride, on which the rider has just paused.

```sh
cargo run -p takeapull-gui -- --shot target/pause.png --at 1943 --event pause:1940-1960
```

With `--help` after the `--`, both programs say what else they can do.

## How a ride goes through the crates

1. **`formats`** reads a workout file and makes a `Workout` of it, a type of **`core`**. The built-in library goes the same way, through **`store`**.
2. **`ride`** sets the workout against the rider's threshold power and refuses one that asks for too many watts (`RidePlan`), and opens the devices (`Connections`): real ones through **`ble`**, or simulated ones from **`sim`**. Both look the same from here on: one channel for commands, one for events.
3. **`engine`** runs the ride. It holds the clock of the workout, sends each target to the trainer, notices a pause, and gives out one row a second.
4. **`store`** writes these rows to the disk as they come. [dataset.md](dataset.md) says what is in them.
5. **`cli`** and **`gui`** show the state that the engine gives out, and send back what the rider presses. They decide nothing about the workout. In the window, **`figure`** says where every bone of the drawn rider is.
6. At the end `formats` makes a FIT file of the ride.

`commons` is empty until the dataset takes its first donations.

Four rules keep this in shape:

- **The engine knows no device and no screen.** It depends on `core` alone, so a whole ride can be tested in a fraction of a second. If the engine seems to need something from Bluetooth or from the window, it belongs in the types that they share, in `crates/core/src/device.rs`, or in `ride`.
- **`cli` and `gui` are thin.** They send commands and show what comes back. Every event carries the second of the ride in which it happened, so neither keeps a time of its own, and what works in one works in the other.
- **A ride is added up once,** in `core`, one recorded second at a time. The result lies beside the ride as `summary.json` and can be made again from the rows. Whatever shows a number reads summaries, and never the rows.
- **A permissive crate never depends on a GPL one.** `core`, `formats` and `commons` are under MIT or Apache 2.0, so that other apps can use them. All others are under the GPL and may use everything. The licence is in the `Cargo.toml` of each crate, and `scripts/check-licenses.sh` checks the rule.

## Where to start

| You want to change | Start in | And look at |
|---|---|---|
| how a workout file is read | `crates/formats/src/zwo.rs` or `erg.rs` | the tests at the end of each file |
| a command, or what it prints | the file in `crates/cli/src` with the name of the command | `crates/cli/tests`, which run the program itself |
| what happens on a ride: pauses, skips, targets | `crates/engine/src/engine.rs`, whose first comment explains the clocks | `crates/engine/src/engine_tests.rs` for single moments, `crates/engine/tests/sim_rides.rs` for whole rides |
| how a trainer or a sensor is understood | `crates/ble/src/decode` for what it says, `controller.rs` beside it for what it is told | `crates/ble/tests/t2_fixture.rs`, which reads packets of a real trainer |
| a screen | the file in `crates/gui/ui` with its name; all places are in `layout.slint`, all colours and sizes in `tokens.slint` | [design.md](design.md), and the pictures below |
| what is recorded or stored | `crates/core/src/session` for the rows, `crates/store/src` for the files | [dataset.md](dataset.md), which has to change with it |

Most files begin with a comment that says what they are for. For one crate as a whole that is `src/lib.rs`, and `src/main.rs` in `cli` and `gui`.

## Tests

Those of one crate, and those with a word in their name:

```sh
cargo test -p takeapull-formats
cargo test -p takeapull-engine pause
```

**The pictures of the screens.** `crates/gui/tests/gallery` has a picture of every screen. The test draws them all again and fails if one is different:

```sh
cargo test -p takeapull-gui gallery -- --include-ignored
```

It then names two files for each such screen: the new picture in `target/gallery/new`, and in `target/gallery/differs` what is not as it was. Look at both. If the screen is meant to be like that, take the new pictures over and put them into the same commit:

```sh
cp target/gallery/new/* crates/gui/tests/gallery/
```

The pictures were made on a Mac. On Linux and Windows the test is one of the ignored ones, and `--include-ignored` runs it all the same. If it fails there before you have changed anything, take nothing over and tell us in the issue.

The rider is not in these pictures, because every graphics card draws the figure a little differently. To see it, make a picture with `--shot`.

**The ignored tests.** A plain `cargo test` leaves some tests out, and says how many. Each one says why at its `#[ignore = "..."]`: mostly it needs a graphics card, takes minutes, or is a measurement and not a check. If you have changed what one of them is about, run it by its name, such as this one, which rides every workout of the library to its end:

```sh
cargo test -p takeapull-cli --test library_rides -- --ignored
```

## Before the pull request

The three checks in [CONTRIBUTING.md](../CONTRIBUTING.md#code) have to pass. CI runs them again, and more:

- Clippy and all tests on Linux, Windows and macOS;
- the whole library, ridden on the simulator;
- the pictures of the screens on Linux and Windows as well. If one is different there, CI keeps the new pictures for a week, and you can download them from the page of the run;
- the licences of everything that the permissive crates depend on.

## Commits

One line says what changes: a type, a scope and a summary in lower case, as an order and without a full stop, in 72 characters at most.

```
fix(formats): skip byte order mark in erg header
```

- The types are `feat`, `fix`, `docs`, `test`, `refactor`, `perf` and `chore`.
- The scope is the name of the crate, or `repo`, `docs`, `dataset` or `ci`.
- If one line is not enough, add a blank line and a few points that begin with a dash.
