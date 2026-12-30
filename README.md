<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/logo-dark.svg">
    <img src="docs/media/logo-light.svg" alt="take a pull" height="36">
  </picture>
</p>

<p align="center">by <a href="https://github.com/nchuguevskiy"><b>Nikita Chuguevskiy</b></a></p>

<h1 align="center">Nothing moves for show.</h1>

<p align="center">
  Take a Pull is a free, open-source training app for smart trainers.<br>
  The rider on its screen turns her legs at your cadence and breathes faster when you work harder.<br>
  Every dot on a wire is one reading, on its way from a sensor to its number.
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="docs/media/ride-phone-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/ride-still.webp">
    <source media="(max-width: 600px)" srcset="docs/media/ride-phone.webp">
    <img src="docs/media/ride.webp" alt="The ride screen. A countdown ends, the target jumps from 149 to 405 watts, the power climbs after it, and the rider gets out of the saddle. Then the sprint is over, and she sits down again.">
  </picture>
  <br>
  <sub>The real app, on a made-up ride.</sub>
</p>

<p align="center">
  <a href="#get-it"><picture><source media="(max-width: 480px)" srcset="docs/media/key-download-phone.svg"><img src="docs/media/key-download.svg" alt="Download" height="48" hspace="3"></picture></a>
  <a href="#will-it-work-with-your-trainer"><picture><source media="(max-width: 480px)" srcset="docs/media/key-test-phone.svg"><img src="docs/media/key-test.svg" alt="Test your trainer" height="48" hspace="3"></picture></a>
  <a href="#no-trainer-no-screen"><picture><source media="(max-width: 480px)" srcset="docs/media/key-code-phone.svg"><img src="docs/media/key-code.svg" alt="Write code" height="48" hspace="3"></picture></a>
  <a href="#data-first-then-models-then-a-better-app"><picture><source media="(max-width: 480px)" srcset="docs/media/key-give-phone.svg"><img src="docs/media/key-give.svg" alt="Give a ride: not open yet" height="48" hspace="3"></picture></a>
  <br>
  <sub>macOS, Windows, Linux · no account, no subscription, no paid tier, ever · an early version</sub>
</p>

## She is computed, not played

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="docs/media/poses-phone.webp">
    <img src="docs/media/poses.webp" alt="Both riders on the bike, each in six positions: on the hoods, in the drops, low over the bar, climbing out of the saddle, standing, and sitting up to rest.">
  </picture>
</p>

There is no film of her. Every frame is worked out on the spot: where each bone has to be, at your cadence and your effort. That takes less than 10 microseconds.

At 60 turns a minute her hips sway 28 % further than at 90, because the hips of real cyclists did, under motion capture. You can ride as her or as him.

<p align="center">
  <a href="research/README.md"><picture>
    <source media="(max-width: 600px)" srcset="docs/media/pelvis-phone.svg">
    <img src="research/pedalling/curves.svg" alt="Small charts of one turn of the cranks, measured on real cyclists in the saddle and out of it: legs, pelvis, trunk, upper back and head. In the saddle the pelvis and the upper back move little. Out of it they swing several times as far.">
  </picture></a>
</p>

[How the riders move](docs/figure.md) · [the 3D models](assets/README.md) · [the measurements](research/README.md)

## 232 workouts, ridden again on every push

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="docs/media/library-phone.svg">
    <img src="docs/media/library.svg" alt="All 232 workouts of the library, each drawn as one rounded line, from flat recovery rides to the spikes of sprint workouts.">
  </picture>
</p>

Whenever the code changes, a simulated trainer rides every one of them to the end. They are written for this app and free for any use, from half an hour of recovery to three hours of endurance. Your own `.zwo`, `.erg` and `.mrc` files open too, and every ride stays on your disk, with a FIT file for other programs.

## Fifty rides without a rider

<p align="center">
  <img src="docs/media/boards.webp" alt="Two small nRF52840 boards lying on a table.">
</p>

Before I ride a release, two small boards do. I built emulators of a smart trainer, a heart-rate strap and the legs on the pedals, and two nRF52840 boards put them on the air. The app talks to them as it would to real devices.

They do on command what a good trainer hardly ever does: drop the link in the middle of an interval, come back under another address, stop answering, round the load they were given. About fifty such rides, on macOS, Windows and Linux, come before every release. More than twenty faults turned up this way, before anybody could ride into them.

The emulators and the firmware build for the boards will be published too.

## Will it work with your trainer?

With mine it does: a Cycplus T2, the only trainer it has ever met. It speaks FTMS, the Bluetooth standard for trainers. Three minutes on yours will tell the rest:

```sh
takeapull check
```

It finds your trainer, changes the load a few times, lets go, and then breaks the link once on purpose, to see whether the trainer comes back. You see the result at once. The report holds make, model, firmware and what happened. No names, no serial numbers, no heart rate. You read it first, and with `n` it never leaves your disk.

| Trainer | Firmware | Result | System | Date | Tested by |
|---|---|---|---|---|---|
| Cycplus T2 | 1.2.5 | works | macOS | 2026-12-27 | by us |
| [**Yours?**](https://github.com/takeapull/takeapull/issues/new?template=trainer-report.yml) | | | | | |

A trainer that does not work gets its row too, and that report is worth just as much. [How to run it](docs/test-your-trainer.md)

## No trainer, no screen

```sh
# an hour of tempo in one minute, on a simulated trainer
cargo run -p takeapull-cli -- ride tp-kick-60-40 --ftp 250 --sim --speed 60 --data-dir target/try
```

It is written in Rust, and all of it can be ridden without hardware and tested without a window. That is how my AI agents work on this project, and how you or yours can. There is nothing to sign: your code comes in under MIT-0 and stays yours.

Here is where I need help: a ride for somebody who cannot see the screen. Today the window tells a screen reader nothing, and nobody has decided yet what a ride should say aloud and when it should keep quiet.

[The open work](https://github.com/takeapull/takeapull/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22%2C%22good+first+issue%22) · [Working on the code](docs/working-on-the-code.md) · [How to contribute](CONTRIBUTING.md)

## Data first, then models, then a better app

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="docs/media/commons-phone-still.svg">
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/commons-still.svg">
    <source media="(max-width: 600px)" srcset="docs/media/commons-phone.svg">
    <img src="docs/media/commons.svg" alt="A drawing in four steps. Your ride: a green line with name, place, date and serial number. What you give: the labels are gone, the line stays. One of many: it stands in a wide field of other rides. Your next one: a planned workout whose last set is marked, it may get hard here.">
  </picture>
  <br>
  <sub>A drawing of the plan. A simulator rode these lines; nobody has given a ride yet.</sub>
</p>

I know what an app like this lives on, and it is not the screen. Will you hold the last set? What is your threshold today, without a test? Which workout suits you tonight? Only data can tell, and models trained on it.

So the plan is **Watt Commons**: riders give rides to one open, public dataset, and anybody can train models on it, to make this app better or to build their own. The same data for everybody, me included.

It is still a plan, and no ride can be given today. Two things to know before you ever give one: a ride is not anonymous, because power, second by second, is a kind of handwriting, and a published copy cannot be called back. Until then, just ride. The app already keeps on your disk what a gift will need, and sends none of it. [What a ride would hold](docs/dataset.md)

## Take a pull

In a paceline every rider takes a turn at the front, a pull, and the group goes faster than any of them alone. One more row in the table of trainers means more to me than a star.

Take a Pull is made by one rider with the help of AI coding agents. A person decides, looks at every screen, and rides every release on a real trainer. That rider is me. Questions go to [Discussions](https://github.com/takeapull/takeapull/discussions), and I answer twice a week.

## Not yet

It has been ridden on one trainer, on macOS. On Windows and Linux it has only met an emulated one. No ANT+, no power meter or cadence sensor beside the trainer, no ramp test, no plan that adapts to you. And no roads, no races, no other riders: other apps do that well.

## Get it

**Download it for [macOS](https://github.com/takeapull/takeapull/releases/latest/download/takeapull-macos.zip), [Windows](https://github.com/takeapull/takeapull/releases/latest/download/takeapull-windows.zip) or [Linux](https://github.com/takeapull/takeapull/releases/latest/download/takeapull-linux.tar.gz).** Open it and turn the pedals: the app takes the trainer that wakes up. No trainer at hand? Press *Try without a trainer*, and the app brings a simulated one.

The builds are not signed, so your system will warn you. [The guide](docs/open-the-app.md) shows the way through, with pictures. Or [build it yourself](docs/building.md), with Rust and a few minutes.

Nothing goes out until you say yes. The app asks whether it may look for new versions, and waits for your answer. After a yes it asks GitHub, once a day at most and never during a ride. GitHub sees your internet address and nothing about you or your rides. No telemetry, no crash reports, and you can ride without a network. [More](docs/privacy.md)

## Licence

The app: [GPL-3.0](LICENSE). Its libraries: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The workouts: CC0. The [3D riders](assets/README.md): CC BY-SA 4.0. The [motion research](research/README.md): CC BY 4.0, with its source named there.

The name and the logo are not part of these licences: a changed version needs a name of its own. [The rule is short](docs/name-and-logo.md).

Take a Pull is training software, not medical advice. FIT is a file format by Garmin, and the app writes it with [code of its own](docs/fit.md). The project has no ties to Garmin or to the makers of the trainers named here; all trademarks belong to their owners.
