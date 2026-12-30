# Decisions

What holds today, and why. What is still open is in [the plan](plan.md#still-open).

## The project

| what | choice | why |
|---|---|---|
| Names | Take a Pull is the app and the project, Watt Commons the dataset | |
| Programs | `takeapull` and `takeapull-gui` | the same word as the project and its domain, `takeapull.com`. A short one would be `tap`, and other programs have that already |
| Project home | the GitHub organisation `takeapull` | every version asks that address for a newer one, so it must not change |
| Identifier of the app | `io.github.takeapull.takeapull` on macOS and Linux | it follows the address on GitHub and waits for no domain. Flathub asks for at least four parts |
| Code licence | libraries `MIT OR Apache-2.0`, app `GPL-3.0-or-later` | any app can use the libraries, and forks of the app stay open |
| Licence of the workouts and the dataset | CC0 1.0 | anybody may use them for anything |
| Licence of models and motion research | 3D models CC BY-SA 4.0, research CC BY 4.0 | changes to the models stay open, as forks of the app do. The research comes from a dataset under CC BY 4.0 |
| Code from others | under MIT-0, without a DCO or a CLA; what is not code under CC0. A tick in the pull request is enough | an app store may ask for another licence later, and then nobody has to be found and asked |
| Workouts from others | welcome under CC0, in plain words in an issue form; we write the file | a coach need not know the format |
| Name and logo | a changed version goes out under a name, a logo and an icon of its own, see [the rule](name-and-logo.md) | a rider should know whose app it is |
| Where people talk | GitHub Discussions | searchable, and no second account beside the issues |
| AI agents | they help, and a person decides, looks at every screen and rides every release on a real trainer | no release without a ride on real hardware |

## The app

| what | choice | why |
|---|---|---|
| Player | written from scratch | it records in the shape of the dataset, and we choose the licence |
| Language | Rust | one core under the command-line tool and the window |
| Interface | a native window with Slint, under its GPL option; no terminal interface | light and quick, and a look of its own. Slint is GPL-3.0-only, so the shipped program is GPLv3 only |
| Command-line tool | permanent | the bench for hardware, and what tests and agents can drive without a screen |
| Platforms | macOS 14.2 or later, Windows, Linux | the sound library `cpal` needs 14.2. A trainer counts as supported on a system only after a real test there |
| Files to download | unsigned, for the three systems, until there are certificates | building by hand would keep out most riders whose trainers need a test |
| Signing on a Mac | ad hoc, by `scripts/bundle-macos.sh` | macOS takes every changed build for another app and asks for Bluetooth again, or by some reports refuses without asking. Then `tccutil reset BluetoothAlways io.github.takeapull.takeapull` helps |
| Looking for a new version | only after the rider has said yes, rarely, never during a ride. It shows that there is one and opens its page | the only call that the app makes by itself, see [what stays with you](privacy.md) |
| Look | one theme on black, one colour for each quantity, warm for heart rate only, see [the design](design.md) | a glance from the saddle has to be enough |
| Typeface | Sofia Sans Semi Condensed, with tabular figures frozen into the font files | open licence, Latin and Cyrillic, and the narrowest numerals of the four that were compared |
| Logo | four dots in a row, the front one in the accent; the icon is the same row seen closer | the name, drawn. Four small dots would be lost in an icon |
| Rider on the screen | 3D models, six poses, moved live by the crate `figure`, see [how the riders move](figure.md) | neither a drawing in code nor traced art was good enough |
| Cost of the ride screen | 20 % of one core of an M1 Pro at the most, and the first picture within half a second | measured in [the design](design.md#cost). There is nothing left below that ceiling, so nothing new may add to it |
| Sound | two short tones, made in code | no sound files to license, and no decoder |
| Words for metrics | "Weighted", "Intensity" and "Load" on the screen, the same in code and schema | the formulas are published, but NP, IF and TSS are trademarks of the company behind TrainingPeaks |
| FIT | an encoder of our own, nothing from Garmin's SDK, see [FIT files](fit.md) | the terms of the SDK forbid passing it on or changing it freely |

## The ride

| what | choice | why |
|---|---|---|
| Power | from FTMS Indoor Bike Data; from Cycling Power only if a trainer has no FTMS | on the T2 both say the same, and one subscription brings power, cadence and speed |
| Pause | when the trainer is lost, and after 3 s without pedalling. It ends when the pedals turn again. One made by hand ends by hand, or by pedalling once the pedals have stood still for 3 s in it | every pause is recorded with its cause |
| Start of a step | its first 5 s do not count when a set is judged as held | the trainer needs a moment. The T2 takes 0 to 1 s up to an effort and 1 to 2 s back to the rest, and others may be slower |
| Question before a ride | none | the screen that waits for the first pedal stroke stays quiet |
| Search for sensors | without a break for 2 minutes after the start of the app, Bluetooth coming on, "Start", the end of a ride, a lost link and the choice of a sensor, and while a screen waits for one. Otherwise a known sensor is tried after pauses that grow to 30 s | a search takes radio time from everything else on Bluetooth, and power. Whoever wakes a known trainer later waits half a minute at most |
| Real devices in the window | only an open window comes near Bluetooth; pictures and tests run on a script or on the simulator | nothing takes control of a trainer without a rider in front of it. The type `Open` in `crates/gui/src/window/mod.rs` is the only way, and clippy refuses every other |
| One app at a time | for each data folder | two would write over each other and ask one trainer for two rides |
| Short rides | one with less than 60 s of riding is not kept by the window; the command line keeps all | a ride of seconds is a try |
| Closing the window | ends the ride and stores it, and nothing is ever removed at the start | a ride is not lost by a slip |

## The data

| what | choice | why |
|---|---|---|
| A session on the disk | one folder with `session.json`, `stream.csv` and `events.jsonl`, in the shape of [the dataset](dataset.md) | written every second, and readable without tools |
| Where the truth is | in these files. There is no database | files can be looked at, copied and kept |
| Summary | one for each session: exact histograms of power, heart rate and cadence, the power curve and the result of each step | lists and history read summaries and no streams. Time in a zone follows from them for any threshold |
| Seconds that count | paused ones are left out, and those without a reading are skipped and not counted as zero | the figures describe riding, and a lost sensor does not pull them down |
| Workouts | 232 of our own, in `.zwo`, see [the library](workouts.md) | no libraries of others are shipped. Riders open their own files |
