# Plan

What the project is for, what works, and what comes next. The order matters more than dates.

## Why

Open workout players exist already. What does not exist is a live, open dataset that holds the planned workout beside what the rider did and how it felt. Adaptive training is built on such data, and today only commercial platforms have it.

```
pool the data → train the models → build a better app
```

The app comes first, because it records the data. And riders come for the app, not for the data. So it has to be worth choosing for its own sake: light, quick, and good to look at for an hour.

## What works today

The work goes in waves. Each has a branch of its own and comes to `main` in one pull request.

- **Waves 0 and 1, a ride from the command line:** trainer and heart rate over Bluetooth, the engine that rides a workout, the recording, the simulator and the FIT file.
- **Wave 2, the app:** the window with the ride and its rider, the library and one's own files, the summary, the calendar, the progress, the test of a trainer, and files to download for macOS, Windows and Linux.

It has been ridden on one trainer, on macOS. [Tests on real hardware](hardware.md) says what was measured.

## What comes next

### Wave 3: easy to get

A rider installs the app like any other and stays up to date.

- one tag builds, tests, signs and publishes for the three systems
- installers: a notarised image for macOS, an installer or a Store package for Windows, `.deb` and AppImage for Linux; then Homebrew and winget
- a new version replaces the old one from inside the app, once the builds are signed
- the emulated trainer in CI, on Linux first
- a website without accounts and trackers: what the app is, downloads, the table of trainers, the guide

### Wave 4: take a pull

Riders press "Donate data", and the first public snapshot of Watt Commons appears.

- the schema, frozen as version 1
- the donation: names, addresses, position, serial numbers and the real date are taken out on the device, and the rider sees what goes before it goes. Also for rides from before the consent, if the rider includes them
- the intake: an API beside the website, and snapshots on public hosting
- a profile of the rider, asked once at the donation; the history of the threshold, and a ramp test
- storage: whether the streams of old rides are packed into a columnar file, and whether a catalog beside them is worth it. The files stay the truth
- time in zones, how each interval was held, whether two power sources agree, and a hint when a trainer needs calibration
- old rides: from FIT files and from GoldenCheetah
- a loader for Python and a tool that checks the data, a loader that brings GoldenCheetah OpenData into the same schema, and the format written down for other apps
- the name Watt Commons in [the rule for name and logo](name-and-logo.md)

It waits for a legal review of the consent and for the intake, see below. The app never needs the website or the intake to work.

### Wave 5: models

- public benchmarks on Watt Commons: estimating the threshold, predicting that a workout will fail
- open baselines, with the code for training and the weights
- models that run in the app, on the rider's own computer
- workouts suggested by rules first, and learned when the data allows. What was offered and what was chosen is recorded from the start

### Wave 6: wider reach

- phones
- training plans
- uploads to Strava or intervals.icu, only when the rider asks for one

## True for every wave

- **Real hardware.** A trainer counts as supported only after a real test.
- **The schema.** A recorded field that is not in [dataset.md](dataset.md) is a bug.
- **No network by default.** Every new call needs a reason and the rider's word.
- **Testable without hardware and without a screen.** Everything can be tried with the simulator and the command line, and every screen can be drawn into a picture by a test.

## Still open

What is decided is in [decisions.md](decisions.md).

### The app

- **Windows and Linux.** Nobody has ridden there on a real trainer yet, only on an emulated one.
- **More sensors.** A cadence sensor or a power meter beside the trainer is not read yet.
- **A sprint in a step without a target** meets almost no load, because the trainer gets its lowest power there. A simulated flat road would let the rider push against something.
- **A trainer without cadence.** The drawn rider sits still although the ride goes on. A calm turn of the legs would be better, with the number left empty.
- **A trainer that never answers a target.** Such a write ends the link after a moment, and the app links it again and tries once more, without end. After some rounds it should count as one that only sends readings, and the rider should be told.
- **A computer that sleeps in a ride,** because the lid was closed or the battery was empty. The recording says so, the screen does not, and the trainer may go on braking meanwhile. `takeapull check` notices it and takes the load away first.
- **Screen readers.** The window tells them nothing yet. Every control needs a name and a role, and the ride a way to say its numbers.
- **The list of sensors in the settings.** One that is not linked yet takes no press and looks as if it did.
- **Without a graphics card** the app begins again as a second program that draws with the processor, and the first one waits for it. Whoever ends only the first one leaves the second with its window and its ride.

### The names

"take a pull" and "takeapull" were searched in TMview on 2026-12-30, in the classes 9, 28, 41 and 42, and nothing was in the way. No lawyer was asked. Not searched yet: the name Watt Commons, which has time until wave 4, the logo and the icon, and the status of NP, IF and TSS.

### Before the first donated ride

| question | where it stands |
|---|---|
| Intake | It will be an API beside the website. Open: where it is hosted, what it logs, how it keeps out garbage without accounts, and who pays |
| Law | Heart rate is likely health data under the GDPR. A donated ride is not anonymous, because a random number and coarse facts go along, and it cannot be called back once it is public. Is a consent to publish under CC0 specific enough? Whoever runs the intake answers for the data. One legal consultation comes before the first snapshot |
| Who keeps it alive | GoldenCheetah OpenData stopped when its server went offline. Snapshots should lie in public archives with a DOI, and anybody should be able to run the release |
| Dates | shifted by whole weeks, for each rider. The open points are in [dataset.md](dataset.md) |
| Outdoor rides | taken, without position. They bring more rides and real maximal efforts, and a higher risk that somebody is recognised |
| Quality | Duplicates, trainers that measure wrong, garbage on purpose. It needs rules, marks and perhaps a place where doubtful rides wait |
| Who donates | Probably mostly trained men with technical jobs. The coarse fields of the profile are there to measure that, and models must be judged for each group |

### Later

- the licence of the models, and who looks after the benchmarks
- other open players, such as olympus and Auuki: whether they want to use the format of the donation
- what a trainer has to pass to count as verified
- voluntary donations of money: by which way, and how openly. The running costs should stay near zero
- other sports, such as running and rowing: the field `sport` leaves room for them
- being found: a page that compares, and a card of the dataset where researchers look
