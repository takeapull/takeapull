# FIT files

FIT is a file format by Garmin. The app writes it with code of its own and contains no code from Garmin's FIT SDK. The project is not affiliated with or endorsed by Garmin.

`takeapull export` and the summary of a ride write one kind of FIT file, an activity, so that other programs can open it. The encoder is in [`crates/formats/src/fit`](../crates/formats/src/fit/). The app reads no FIT files.

## Rides that nobody rode

A ride on the simulated trainer can be written as a FIT file too, and such a file can end up in a training diary. So it is marked twice:

| | On a real trainer | On the simulator |
|---|---|---|
| `product_name` in `file_id` | `Take a Pull` | `Take a Pull simulator` |
| `product` in `file_id`, with the manufacturer `development` | 21584 | 21587 |
| Name of the file, from the app | `2026-12-23 Threshold 3x9 min.fit` | `2026-12-23 Simulated Threshold 3x9 min.fit` |
| Name of the file, from `takeapull` | `activity.fit` | `activity-simulated.fit` |

**The rule for every importer: a file with either of the two marks inside is not taken**, and the rider is told why. The name of the file is there for people and decides nothing. Files that were written before 25 December 2026 have no mark, and a program that writes the ride anew may drop it.

## Programs that have read our files

| Program | When, and on which system | What it was given | Result |
|---|---|---|---|
| [GoldenCheetah](https://www.goldencheetah.org) 3.8, build 5015 | 25 December 2026, Windows 11 in a virtual machine | two simulated rides of an hour, one of them with a pause of 31 s | both open, and the figures agree |
| [intervals.icu](https://intervals.icu) | 11 December 2026, in the browser | a ride of 100 s on the Cycplus T2, ended by hand | opens |

In GoldenCheetah these were compared, for both rides: duration, riding time, average and highest power, average and highest heart rate, average cadence, work and the 28 laps. All of them are the same as ours. So are the figures derived from them: 167 W weighted power and a load of 70 at a threshold of 200 W. It shows an intensity of 0.834 where we say 0.84.

What looks different there:

- The device is called "Development". Garmin gives numbers to makers of devices, and we have none, so the file says that it comes from a program in development. The name of the app is in the file, but GoldenCheetah does not show it.
- A pause that falls between two steps is counted to one of the two laps, so that lap is longer by the pause.

GoldenCheetah has not been given a ride on a real trainer yet. If you try another program, [tell us what it made of the file](https://github.com/takeapull/takeapull/issues/new).

## Where the numbers came from

A FIT file names its messages and fields by numbers: 20 is a record, and 7 in a record is the power. The encoder uses about eighty such numbers, all of them in [`profile.rs`](../crates/formats/src/fit/profile.rs). This is what the repository shows of their origin:

- The encoder was written for this project on 10 December 2026, with the help of an AI coding agent. The comments in the code name one source, the public description of the FIT protocol. Two numbers for the times between heartbeats came on 24 December.
- [That description](https://developer.garmin.com/fit/articles/fit-protocol/fit_protocol.html) explains how a file is built. It prints only a few of the numbers and refers to the SDK for the others. **Nobody wrote down where each of the others was looked up,** so we cannot say it here either.
- No file of the SDK was ever in this repository: not its table `Profile.xlsx`, no source code and nothing generated from them.
- The tests read what the encoder writes with [`fitparser`](https://crates.io/crates/fitparser), an independent decoder under the MIT licence, and compare names and values. That decoder is generated from Garmin's SDK. It is used in tests only and is not in the app.

A reader understands a file only if its numbers are the ones that everybody uses, so there was nothing to choose in them.

## What must not change by accident

The terms of Garmin's SDK forbid passing it on or changing it freely. So neither the SDK nor its table comes into this repository, and no library that ships them comes into the app. Reading FIT files is planned for wave 4, and that is when this matters most.
