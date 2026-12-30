# How the check decides

[The test of a trainer](test-your-trainer.md) takes you through six short parts and then says whether your trainer works with Take a Pull. It begins with *Test my trainer* in the app or with `takeapull check` in a terminal, and both decide by the same rules. This page is for whoever wants to know what the check looks at, by which rules it decides and what the numbers in the report mean. You need none of it to ride the check.

It does not measure how exact a trainer is: the way you pedal moves the watts more than the trainer's own error does.

## The six parts

| Part | What you do | What we look at |
|---|---|---|
| 1 | pedal easily for 30 s, in a rhythm that you can keep | what the trainer sends, and how often |
| 2 | keep the same rhythm for 35 s, in the same gear | does the load come when the app asks for it? |
| 3 | keep the same rhythm for 30 s, in the same gear | does it rise when the app asks for more? |
| 4 | keep the same rhythm for 30 s, then turn them faster for 15 s | does it go down again, and who sets it: the trainer or your legs? |
| 5 | stop pedalling, then go on | does the load come back when you go on? |
| 6 | pedal on easily | does it let go, and does it come back when the app breaks the link on purpose? |

The easy power is the one you choose at the start. The highest target is half as much again, and never above 150 W, whatever your trainer says it can do.

During the targets the screen shows how fast you turn the pedals, and not your watts. That is on purpose: whoever sees the target and the watts matches them with the legs, and then a trainer that ignores its targets looks like a good one.

Once you are asked to turn the pedals clearly faster, in the same gear. A trainer in control keeps your watts where they were. With one that brakes the same all the time they rise with your legs.

If a part was hard to judge because the pedals stood still or turned unevenly, it comes once more. That is not a mistake of yours.

## What stops it

Any key stops the check at once, in the window a click too, and the app takes the load away. It does the same when you stop pedalling in the middle of a target, when something goes wrong in the app and when you close the window.

When the link breaks, nobody can take the load away until it is back. The screen says so: *Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it.* The app looks for the trainer and takes the load away as soon as it is there again. Without power a trainer lets go, so this helps also when the app or the computer is gone. Stop first, then pull the plug: a trainer can live on your pedalling. Ours, a Cycplus T2, went on holding its target with the plug pulled while we pedalled.

The computer stays awake during the check. If it sleeps all the same, because you closed the lid, the key that wakes it does not stop the check. The app takes the load away first, and one of the first four parts then comes once more. If the computer slept while the app broke the link, nobody knows how long the trainer took to come back, and the result is *not finished*.

## After the ride

The result is one word and the reason for it. Under it stands what each of the six parts has shown, such as *Braked harder*, *Stayed off* or *Not tried*.

The app asks you one thing that only your legs know, in the window before the result and in a terminal after it: do the pedals turn freely now? Some riders are also asked whether they changed gear while they pedalled faster. If you did, just say so: then the gear may have kept your watts and not the trainer, and you can ride it once more in one gear.

In the window *Report* shows the whole report, and *Copy* puts it on your clipboard. The window writes no file. In a terminal it stands between two lines of dashes and is written to the file `trainer-report.txt` as well, in the folder in which you typed the command: the one that came out of the download, next to `takeapull` itself. If there is one already, the next is called `trainer-report-2.txt`.

Up to there nothing has been sent, and nothing ever is if you press *Send nothing* or, in a terminal, `n` and Enter. The key on the last page of the report, in a terminal Enter alone, opens our form on GitHub in your browser. What is filled in there stands in the address, so GitHub has it from that moment on, before you submit anything. That is the whole report, unless the address would be too long, as it is with most reports on Windows. Then only make, model and result go along, as far as they are known. The app puts the report on your clipboard, or in a terminal may tell you to copy it from the file, and you paste it into the form yourself. What it will do, you read before you press anything. You read it all once more, and everybody can read it only after you have submitted the form. You need a GitHub account for that. Whatever you add by hand: take it from the report and not from the rest of the terminal, where the names of other devices near you may stand.

## An example

This report comes from the simulated trainer in the app, not from a real one. You can make it yourself without a trainer, with `takeapull check --sim`.

<!-- A test keeps this example equal to what the app writes. -->
```text
Take a Pull trainer report, format 1
It shows whether the trainer works with Take a Pull,
not how exact the trainer is.

verdict: works
why: the load changed at every target, it let go, and it came back after the link broke
found again: 1.6 s

make: Take a Pull
model: Simulator
model from: the trainer
firmware: 1.0
hardware: 1

date: 2026-12-24
app: 0.1.0+0123456789
system: macos 26.6, aarch64
ridden on: a simulated trainer

services: Fitness Machine, Device Information, Cycling Power
says it measures: cadence, resistance level, power measurement
says it takes: resistance target setting, power target setting, indoor bike simulation parameters, wheel circumference configuration
power range: 0 to 2000 W, step 1 W
resistance range: 0.1 to 1, step 0.1
readings: Indoor Bike Data, 2.0 per second: power, cadence, speed
cadence: never 0 with power

target 1: asked 100 W, average 102.5 W, spread 9.0 W, ridden well at 86 rpm, 0.360 km/h per rpm
target 2: asked 150 W, average 152.4 W, spread 15.2 W, ridden well at 86 rpm, 0.360 km/h per rpm
target 3: asked 100 W, average 99.4 W, spread 9.8 W, ridden well at 85 rpm, 0.360 km/h per rpm
faster rhythm: from 85 to 103 rpm, from 31 to 37 km/h, from 99 to 99 W, from 0.360 to 0.360 km/h per rpm
speed: goes with the pedals, as that of a wheel
gear: the rider was not asked
pedals stopped: its load was back after 0.5 s
link dropped: linked again after 1.5 s, under control after 1.6 s
let go: confirmed after 0.1 s
link lost by itself: never
changed by itself: never

answer: 0x00 control, success, 2 times, 60 ms
answer: 0x07 start, success, 2 times, 60 ms
answer: 0x05 target 100 W, success, 3 times, 60 ms
answer: 0x05 target 150 W, success, once, 60 ms
answer: 0x08 stop, success, 2 times, 60 ms
answer: 0x01 reset, success, 2 times, 60 ms
```

## What the result means

| Result | What it says |
|---|---|
| **works** | It changed the load each time the app asked, let go at the end, and came back after the app cut the link. |
| **works in part** | The app reads your power but could not set the load. Or it could, but then the trainer took no more from the app, did not come back when the link broke, or never confirmed that it let go. |
| **does not work** | It sent no power, braked far too hard, lost its link for good, or did not let go. |
| *unclear* | All of it was ridden, and it does not tell. Mostly it helps to repeat it. The trainer gets no row for this. |
| *not finished* | Too little was ridden to say anything, or the app could not connect to the trainer. There is no report then, unless something went wrong in the app itself: that report helps us to repair it. |

These are the rules. The first one that fits decides.

1. No link within 40 seconds: *not finished*. Nothing was tested then, and often another app or a bike computer has the trainer. No power while you pedal: **does not work**. Many trainers send nothing at all while the wheel stands. If nothing ever came, the app asks you whether you turned the pedals, and without a yes the result is *not finished*.
2. More than twice the target, and at least 100 W above it, for 3 seconds: the app stops at once, and the result is **does not work**. The app looks at the average of 3 seconds. If you pushed that hard yourself before the target was asked, the first 10 seconds do not count.
3. The trainer does not let go: **does not work**. What you feel counts more than what the trainer says. A link that breaks off and does not come back within 40 seconds counts the same, even if the pedals turn easily afterwards. If that happened before the first target, or if the computer slept, the result is *not finished* instead.
4. The trainer offers no target power, takes no target as low as those of this check, gives no control, refuses a target or does not answer, at the start or later: **works in part**. If it says that control is not permitted, often another app has it, and the app offers to ride the check again.
5. A target is missed although you pedalled evenly: **works in part**. *Evenly* means at least 50 turns a minute, with a standard deviation of at most 12. *Missed* means that the mean of the last 20 seconds is more than 15 % away from the target, or that fewer than 5 values came in that time. Why 15 %: the high target is half as much again as the easy one, and still 36 % higher where the limit of 150 W cuts it: that is so for an easy power of 110 W, and it is why no more can be typed. 15 % over 110 W are 126.5 W, and 15 % under 150 W are 127.5 W. So the two can never be mistaken for each other, and a trainer that ignores its targets cannot pass.
6. The legs held the target: **works in part**. The app compares the last 8 seconds of the faster part with the part before it. If the watts rise by two thirds as much as the rhythm or more, in per cent, it was the legs. If they change by a third as much or less, it was the trainer.
7. A target or the faster part is missing, because the pedals stood still, the link went, the computer slept or you stopped it, or the check itself failed: *not finished*.
8. All of it was ridden, and it does not tell: *unclear*. That is so
   - when a target was missed and the pedals turned too slowly or unevenly;
   - when a target was missed and the trainer sends no cadence, because nobody knows then how fast you pedalled;
   - when the faster rhythm was not at least 12 % faster, or when the watts did something in between;
   - when the gear was changed for the faster rhythm: see below;
   - when the trainer sends neither a cadence nor a speed. Then the app cannot tell the trainer from the legs, and repeating it does not help.
9. What is left has changed the load at all three targets and let go. The last part decides, in which the app breaks the link on purpose:
   - the trainer is found again within 40 seconds and gives control again: **works**;
   - it is not found again in that time, or gives no control: **works in part**;
   - it never confirmed that it let go, and only you say that the pedals turn easily: **works in part**. The app does not break the link to a trainer that may still brake, so nobody saw whether it comes back;
   - you stopped it before that, or the computer slept: *not finished*.

**The six parts** have a result each: the trainer did what it was asked, it did not, it cannot be told, or the part was not tried. They follow from the same rules and never say anything else than the result as a whole. Only part 5 does not count for that, because in a ride the app asks for the load again after a stop. When a trainer works and its load was not back as asked in part 5, the app says so: *After the stop its load did not return as asked. In a ride the app asks again.* "As asked" means here too that the mean is at most 15 % away from the target, over the last 6 of the 12 seconds that the trainer has for it. If it gives no more power than in part 1, where nothing is asked, its load stayed off.

**The gear.** Whoever shifts down to turn the pedals faster keeps the watts without any help from the trainer. The app sees that when the pedals turn faster and the speed rises by less than half as much. But many good trainers send a speed that is no wheel's: they compute it from the watts, and where the watts stay put, so does that speed. The three targets tell the two apart, because you keep your rhythm and your gear over them. If the speed for each turn of the pedals is higher by 5 % or more at the higher target than at both easy ones, the speed is computed and says nothing about your gear. In every other case the app asks you. If you say that you did not shift, that counts, and the report says that it is your word. If you say that you did, you can ride it once more, and if you shift again, it stays *unclear*.

The report holds the speed for each turn of the pedals (`km/h per rpm`) for every target and for the faster rhythm, so whoever reads it can check this.

For a trainer that sends no cadence the app takes the speed instead, for the rhythm on the screen, for the faster part, and to see whether you pedalled evenly: a standard deviation of more than 15 % of the mean speed is uneven.

### The numbers in the report

The result has no watts in it. They stand further down in the report, one line for each target, for whoever wants to look into it. In the example above:

- `average 102.5 W`: the mean power of the last 20 seconds of the target.
- `spread 9.0 W`: how far single values lie around that average (one standard deviation).
- `braked too hard: asked 100 W, average of the last 3 s 301 W` is not in the example. This line is there only if the app stopped the check for that reason.
- `its load was back after 0.5 s`: the time from the moment you pedalled on in part 5 until the average of 3 seconds was near the target again, by 5 % or, below 100 W, by 5 W.
- `under control after 1.6 s`: the time from the moment the app breaks the link until the trainer is under its control again. The screen shows it too.

The watts are the trainer's own reading, and your legs are in them: somebody else on the same trainer gets other ones. So they are no mark for the trainer, and two trainers cannot be compared by them.

## What "tested" means in the table

A trainer is tested when somebody has ridden the check on it and it came to a result. The row says whether that trainer works with Take a Pull, and not how exact it is.

- **by us**: we rode it ourselves, on a trainer that we own.
- **by a rider**: a rider sent the report that the row links to. We read it and did not repeat it.
- **no report yet**: we do not know.

A row says what happened with this firmware on this day; it is not a promise.

For maintainers: `takeapull check --row FILE` turns a saved report, or a whole issue, into its row: trainer, firmware, result, system, date, and who tested it. It refuses reports of the simulator and checks that were unclear or not finished. `--link` adds the link to the issue, `--named` gives the name of a trainer that does not say its model, or replaces one that riders would not recognise, and `--by-us` says that we rode it ourselves.

## When something goes wrong

- **Your trainer is not found.** Close every other app and turn the pedals. The window goes on looking by itself. In a terminal type `a` and Enter to listen again. If it still does not show up, that is worth a report too: open [the form](https://github.com/takeapull/takeapull/issues/new?template=trainer-report.yml) and write "none" for the report.
- **Your Mac does not ask about Bluetooth, and nothing is found.** Open *System Settings*, *Privacy & Security*, *Bluetooth*, switch on your terminal app there, quit that app and open it again. For the window it is *Take a Pull* in that list.
- **The check fails and you want to help find out why.** Run `takeapull check --trace trace.txt` and add that file to your report. It says when the link came and went, what the app asked of the trainer, with the watts of each target, and what the trainer answered and how fast. It names no device and holds none of your power, pulse or cadence.
- **No time today?** [Tell us which trainer you have.](https://github.com/takeapull/takeapull/issues/new?template=my-trainer.yml) It takes half a minute.
