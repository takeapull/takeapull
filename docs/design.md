# Design

How the app looks and why.

At the centre is the living machine: the rider, the bike and the trainer in motion, with the real readings running from the sensors to the numbers, over the workout drawn as a row of blocks. The crate `gui` draws it.

## Principles

- **Readable from the saddle.** The rider is 1.5 m away, sweating, and has one glance. At the 1600×1000 design size no text on the ride screen is smaller than 28. Only the shortcuts on keys are, at 20, on a pause and under the questions of [the test of a trainer](#the-test-of-a-trainer): they are for somebody at the keyboard.
- **Quiet until it matters.** What works is thin and quiet. What asks for attention changes its shape: a wire that is cut, a wire that comes in beside the target.
- **One colour, one meaning.** A colour belongs to one quantity everywhere: its number, its wire, its sensor and its line.
- **Only the ride moves.** The rider pedals at the measured cadence, every reading sends a dot along its wire, "now" moves on. Nothing moves for show. The one exception is the title, and any key ends it.
- **Honest data.** What was ridden is drawn from the recorded seconds. It is never pulled to the plan, and the plan stays visible under it.

## Where the numbers are

- `crates/gui/ui/tokens.slint` holds every colour, type size, line weight and duration.
- `crates/gui/ui/layout.slint` holds every position. A text is placed by its ink, not by its box: every figure, word and line begins exactly on one of the two margins.

The rules that make the line of a workout are in `crates/gui/src/graph` and `crates/gui/src/steps.rs`, and the look of rider and machine is in `crates/gui/src/rider/style.rs`. Nothing else in the crate has numbers of its own. The design is drawn at 1600×1000 and scaled evenly to the window: there is no second layout for a small one.

The app begins in [full screen](#full-screen). As a window it opens at 1600×1000 or, on a smaller screen, as large as there is room beside the bars of the system, so its keys are never outside. It can get as small as 1000×600, which leaves the smallest text about 9 high, and smaller only where the screen itself is. A laptop with 1920×1080 at 150 % has 1280×720, and the window opens there at 1000×616. At 200 % it has 960×540, and the window is 928×436.

## Full screen

The first time, the app fills the screen. After that it is as the rider left it: whoever rides beside a film changes it once, and from then on the window opens as large as it last was, and in the same place where the system lets it. Wayland does not.

- **It is changed** with "Full screen" in the settings, with F11, and on a Mac with Ctrl, Cmd and F. These keys work on every screen, the ride too. The green button of a Mac counts as much. These three are the only things that the app remembers. Whatever else happens to the window is no choice, such as another program or a question of the system in front of it, or the end of the app. Under Wayland the app follows a change by the desktop and does not remember it, because nobody can tell whether the rider wanted it. Under X11 it does not learn of one. The switch in the settings says what the window does now, whoever has changed it. Escape never leaves full screen: it goes one step back, as in a window.
- **The key to quit.** A window that fills the screen has no frame, and so no cross. A round key with one stands in its place, 32 wide and 12 from the top and the right edge. It is the only thing whose place is that of the window and not of the design, so on a wide screen it is out in the corner, where everybody looks for it. It can be pressed as far as the corner itself: the pointer need not be aimed. It has the ground and the ivory of the other keys with a sign, and no colour of its own. It is on every screen but two: the ride, where the way out is "End ride", and the test of a trainer while somebody is on the bike, where any key and any click stop it. In the title it comes with what is under it. It closes the app as the cross of a window does, with every question that belongs to that.
- **Other shapes.** The design keeps its shape and stands in the middle. What is left around it is the same ground, without an edge or a line: at 1920×1080 96 on either side, at 3440×1440 568, on a screen of 3:2 or 4:3 a strip above and below. Nothing is drawn there but the key to quit, and nothing is moved apart: the rider reads one picture at a glance, and not two with a gap.
- **A Mac** has two kinds of full screen. That of the green button moves the window to a space of its own. It takes about a second, in which the title would already run, and the window for the simulator could not open in its place. The app has the other kind: the window loses its frame and takes the whole screen where it is, at once. There is no menu and no Dock then, as in a game: a menu that slides in when the pointer is at the upper edge would lie over the key to quit. Cmd and Q quit as ever, Cmd and Tab and Mission Control lead to other programs, and there the bars are back. Other windows lie over it as over any other. When the app is opened its window comes to the front once, full screen or not, and never by itself after that. It has the keys of the keyboard then without a click, and has them again when somebody comes back to the app or has answered a question of the system. Whoever presses the green button gets the kind of the system, and the app has its own the next time. The notch covers the highest 14 of the design in the middle, and nothing stands there.
- **On Linux** a question is a window like any other and could lie unseen behind one that fills the screen. So the app is a window as long as a question or the dialog for files is there, and fills the screen again after the answer. On macOS and Windows both belong to our window and lie over it.
- **To try something out,** `--window` opens a window and `--full-screen` full screen, whatever was chosen, and neither is remembered. With `--size` alone it is a window. With `--data` it is one until somebody has chosen in that folder. A picture is that of a window unless it is asked for with `--full-screen`.

What is remembered is in `settings.json`: the choice, and the size and place of the window. If its screen has gone, it opens in its usual size.

## The gallery

A picture of every screen, without the rider, hangs in `crates/gui/tests/gallery`. The seven of the test of a trainer show states that nobody has ridden: `--check` draws them, and only a build for development has it. On a Mac `cargo test` fails when the app draws one of them in another way: it names the new picture and one that shows what is not as it was. Whoever means the change hangs the new ones with `cp target/gallery/new/* crates/gui/tests/gallery/`, and looks at them before the commit.

## Palette

| token | value | used for |
|---|---|---|
| `ground` | `#0c0c0e` | the room |
| `ivory` | `#f3f2eb` | what the plan asks: the target, the time left, the next step. Also what can be pressed |
| `power` | `#c6f432` | the rider's own power, and "now" |
| `cadence` | `#00e4a8` | cadence |
| `heart` | `#ff8054` | heart rate |
| `label` | `#98989d` | the names of values |
| `quiet` | `#77777b` | units, minutes, the bars of zones that the rider has not reached |
| `present` | `#525256` | the block of the step that is ridden now |
| `absent` | `#3a3a3e` | the blocks of the workout, and a wire on which nothing comes |
| `surface` | `#1b1b1f` | a key that waits: another workout, the scale |
| `quiet-on-ivory` | `#5a5a55` | the shortcut on an ivory key |
| `question` | `#4467ff` | the question of the app to the rider, [whether it may look for new versions](#the-question), and [a newer version](#that-there-is-one), and nothing else |

Numbers never change their colour. There is no red accent: beside a heart rate it reads as a warning, and on black it is hard to read from a distance.

## Typeface: Sofia Sans Semi Condensed

Open Font License. Two weights: 700 for numbers and names, 500 for the rest. Sizes 208, 104, 64, 40, 28 and 20, 49.3 for the name of the app on the first screen, and 25 for the question of the app and for a newer version.

- Its numerals are narrow and instrument-like, and it was the only candidate in which a full step label fitted its place. Montserrat, Onest and Geologica are wider.
- Slint cannot switch OpenType features, so tabular figures are frozen into the font files as the default digits.

## Logo

![The mark, the wordmark and the app icon](design/logo-sheet.png)

- **Mark:** a paceline. Four equal dots in a row, the front one in the accent and a little ahead of the others: the rider taking the pull. A dot is 3 units wide, the gaps are 1, 1 and 2, so the row reads 3-1-3-1-3-2-3. The ground is `ground`, the riders behind are `ivory`.
- **Wordmark:** "take a pull", lower case, in the typeface above, bold. On the first screen the mark stands to its right. [The title](#the-title) tells how it gets there.
- **On a light page,** such as the README on GitHub in its light theme: the word and the three riders behind are black, the leader stays in the accent. The app itself has no light theme.
- **App icon:** the same row seen closer: four discs behind one another. Each covers most of the one that follows it, and only the leader is whole.

The icon is drawn by `crates/gui/macos/icon.swift`. In units of its largest size, 1024:

- The body is 824 wide, in the middle, with the corners that macOS 26 gives its own icons. A line of `ivory`, 5 wide and 18 % opaque, goes along its edge, because the black body is lost on a dark Dock without it.
- A disc is 380 wide. The middles are 86, 86 and 116 apart. Each disc keeps the ground around it free, 30 wide and 60 around the leader, so that of each rider behind a crescent of 56 is left.

Two small versions are drawn for their pixels and not scaled down, for places that show a picture as it is:

| pixels | body | discs | distance of the middles | free ground |
|---|---|---|---|---|
| 32 | 26 | four, 10 wide | 4 | 2 |
| 16 | 14 | three, 6 wide; a fourth would only be grey | 2 | 1 |

Windows shows them as they are: `crates/gui/windows/icon.ico` has the version of 16 pixels for sizes below 32, that of 32 below 64, and the large one without its shadow from there on. Linux has the large one as a drawing, `crates/gui/linux/io.github.takeapull.takeapull.svg`, and finds it by the name in the `.desktop` file beside it.

They are not in the macOS app. macOS 26 puts every icon of 16 or 32 pixels that comes in an `.icns` file on a light grey plate, whatever its outline, and one that has exactly the outline of the system's own icons too. Without them the system scales the version of 64 pixels down, and that stays readable.

A row of dots and a row of discs are simple forms that others may use too. The mark and the icon are part of the trademark check that `docs/plan.md` has among its open questions.

## The rider and the machine

Whoever looks at the screen sees a person first, and then on what.

- **The rider** has muted natural colours, soft light and a thin light contour, `#f3f2eb` at 60 %. Hair has a fainter one. Skin and clothes are colour and light, with no lines on them.
- **Bike and trainer** have the materials of the model: painted frame, carbon, rubber, dark anodised metal, steel, each with its own colour, roughness and shine. They stand in the same light as the rider.
- **The machine is dimmed, because the rider comes first.** Its colours have 55 % of the light they have in the model and its reflections 60 % of their strength. In full they would compete with the person. Dimmed like this, one still sees what each part is made of, and the rider, the wires and the numbers stay in front.
- **The contours of the machine** are quieter too, `#d8d8d4` at 28 %. They part dark things from the dark room and from each other. Every part has one; the feet of the trainer have one together, and its vents have one around them. The chain has none, because it is a line itself.
- **What is hidden has no contour.** That of the rider ends where the bike is in front of it. Otherwise it would shine as a row of dots through the holes of the chainring.
- **Spokes** are never drawn thinner than a pixel. In a small window they would fall into dashes.

The colours of the machine and its materials come from the models, `assets/scene`; everything else is in `style.rs`.

## The stepped line

One line draws everything that is measured: power, cadence and heart rate, on a ride, on a pause, in the test of a trainer and in the summary. It also draws a workout that waits on the first screen, in a card or in the calendar, and the sign of the next step. A smaller picture is the same line at another scale, and what is new in the large one is at once in the small ones. It has levels, steps between them, and a slope where the plan has a ramp. On a ride and in its summary the plan is no line but [a row of blocks](#the-blocks), and the ridden line lies on them.

- **Columns.** A column is 30 seconds of the workout. Where that would be too narrow or too wide to read, it is the next longer or shorter time of 5 s, 15 s, 30 s, 1, 2, 5 and 10 minutes. The line keeps its look and its thickness that way: a workout of 20 minutes has columns of 15 seconds, one of 75 minutes or two hours has columns of a minute.
- **Corners.** A corner is an arc of at most 16, on thin lines 8, and never more than half the level beside it. A single column is a round tooth, two are a dome, and a difference of a few pixels is a soft wave without a kink.
- **Slopes.** A ramp is a straight slope from its first height to its last, in every size of the line. Its corners are those of a level, leaning with it: they leave it in its direction and come upright into the step. Where a ramp meets its neighbour without a step the line turns in an arc of the same radius.
- **Planned.** Two levels nearer to each other than the line is thick are drawn as one. A ramp that goes up or down by less than that is a level, and one that comes so near to its neighbour goes all the way to it.
- **Short efforts are never lost.** A sprint of ten seconds is 4 pixels wide in an hour. It is drawn 8 wide at its place and its true height, and takes the room from its neighbours. An effort stands out from both neighbours by at least the thickness of the line; what is as short and does not, joins the neighbour that is nearer in height. Where many short efforts follow each other and there is no room for all, the line shows as many equal teeth as fit, from the first effort to the last and two at least: a picture of the effort, not a count.
- **Ridden.** The heights of the ridden line are made from the power of every second alone. A column lies as far from the target as the rider was from it on average. So a ride that is held lies on the edge of its blocks, half over it and half in it, and every miss is a strip of block over the line or a strip of ground under it. In a ramp a column leans with the plan. In a step without a target it is the mean power. What it costs: a lapse that is shorter than its column is drawn smaller than it was. Ten seconds at half the target in a column of 30 move the line down by a sixth of the target. The first 5 seconds of a step and after a pause do not count, and neither do the few seconds before a pause in which the pedals stand still already. In a short workout a column may have no other seconds than those around a pause: it lies on the plan. The line ends at the height of the number on the screen. For the first 5 seconds of a ride and after a pause "now" waits at the height of the plan, also when the next pause comes in them, and when the legs let go it stays at the height that they had. Legs that turn have not let go, even when they give no power for a while because a heavy wheel still runs faster than they do after a hard step: where their cadence goes on changing, the line goes down with the number. A trainer that repeats the last cadence as long as there is no power does not tell the two apart, and there the line waits until the power is back.
- **No effort that was ridden is ever lost.** An effort or a rest that is too short for a whole column takes its place and its width from the plan, and nothing else: its height is the mean of what was ridden in it, without its first 5 seconds, or of its second half where it is shorter than 10. So a surge that was left out is not there. No column is ever joined to such a level, and once it is drawn it stays.
- **Cadence and heart rate** are drawn as a step without a target is: every column at the mean of its seconds, the open one at the number on the screen. The sizes are shares of the thickness, so a thin line is the thick one made smaller, and a step lower than a third of the thickness is not drawn. The short lines have 20 columns, of 3 s for the cadence and of 9 s for the heart rate, so they show the last minute and the last three. The mean of what they show is in the middle of their height, and from the bottom to the top it is 24 turns or beats. Where the readings are farther apart than that, the lowest is at the bottom and the highest at the top, so nothing is ever cut off, and a new scale comes within the same 0.3 s as a new height. Where a whole column has no reading there is no line.
- **It moves in one way, too.** The open column grows to the right, and a new height comes within 0.3 s, also when the column is closed and goes to its mean. A short line has "now" at its end and travels to the left with time, by whole pixels of the screen, so that it is as sharp as one that stands still.
- **The smallest lines,** those of the calendar, say what kind of a ride it was and no more. A short effort has to stand out by three times the thickness of the line, or it is one with its rest, so surges on a hard effort are one block. Every level of the plan has its own mean, and a long one has one for every column.

The workout is 5 thick, minutes and the ring of "now" 4, wires and small lines 3.

- **The ruler** under a workout has a tick for every minute, 8 long and 4 under the ground, all alike. Under every fifth stands its number, quiet and in the smallest size but one, and under the end how long the workout is, bold and in ivory, `62:30` where it is no whole minute. During a ride and on a pause it has a tick more, in the accent, at "now", and a minute that is nearer than 6 to it gives way. Two numbers are 72 apart at least, so a longer workout has one for every 10, 15, 30 or 60 minutes, and beyond two and a half hours a tick for every five minutes. A number that would come too close to the last one is left out, its tick is not. The rows under a ruler do not say the length once more.

## The blocks

The workout of a ride is a row of blocks to ride on, one for every step that has a target. The ridden line lies over them.

![The ride: the plan as blocks, the ridden line over them, the crests beside power and heart rate](design/ride-blocks.png)

- **Scale.** The threshold power is 280 high. Where the workout asks for more than that, its highest target is. So 40 are left over it, and power up to a seventh over the highest target stands at its true height. What is beyond lies on a lid just under the row of time and work.
- **A block** begins and ends with its step, and the row goes from margin to margin. Two neighbours are 4 apart. Its corners have a radius of 14, the bend of the ridden line less half the gap, so the two have one centre; a narrow block is round by half its width. A ramp is a block whose top leans. A step is what the clock counts: one name, one countdown, one "Skip step". So the block that is lit is always the one that the clock counts. Steps of the file that follow each other at one level target are one, because nothing on the screen says where the next begins: a step that only asks for another cadence, or the last rest of a set before a recovery at the same power.
- **A step without a target** has none. There the ground shows, and the ridden line runs over it.
- **The present block** is a tone lighter. It changes with the step, in one picture. No other part of the workout is brighter than the rest, neither what is ridden nor what is still to come.
- **No block is narrower than 8.** An effort that stands out from both neighbours by 5 or more, and is too short for it, takes the room from the longer one. If it stands out by less it has no block of its own and joins the neighbour that is nearer in height. Where many short efforts follow each other and there is no room for all, the row shows as many equal pairs as fit, from the first to the last and two at least. The block that is lit is then the nearest of the same kind. The ridden line takes its steps from the same places, so it always rises and falls at the sides of a block.
- **Now.** A ring with a dot in it at the end of the ridden line. A dashed upright comes down to it from the row of time and work, over the ground only: it ends at the ring or at the top of the block, whichever is higher, and is left out where less than 8 of it would be seen. Under the blocks the tick of now says where the rider is.
- **Time and work.** Over the upright stands how long the ride is by now and the work so far, `17:20 · 167 kJ`, with the middle of the row on the upright and never beyond a margin. An hour shows from its first second on. Pauses do not count. The row is not there before the ride, and on a pause the words between the picture and the workout take its place.

## The crest

A row of bars beside "Power" and one beside "Heart rate" say how hard it is: seven for the zones of the power, five for those of the heart. They swell where the rider is, like a wave under the figure. Those up to the present zone are lit in the colour of the figure, and beside them stands its name, "Z3".

- **Zones.** Those of the power have their bounds at 55, 75, 90, 105, 120 and 150 % of the threshold power, those of the heart at 60, 70, 80 and 90 % of the highest heart rate. A zone changes only when the figure is 1.5 % beyond a bound, so its name does not flicker.
- **The swell** stands between two bars as the figure stands between two bounds. A bar at the top of it is 30 high, one far from it a dot of 10.
- **It is calm.** The crest stays where it is until the rider is a fifth of a bar away from it, and then goes there in 0.3 s. In endurance and tempo that is 6 to 10 watts at a threshold of 250.
- **Nothing to say.** At 0 watts all bars are quiet dots, because whoever does not pedal is in no zone. A sensor that is lost has nearly dark dots. Without a highest heart rate in the settings there is no crest beside "Heart rate", and none beside a sensor that was never there. The summary of such a ride asks for the maximum.

## Wires

- A wire goes from the place where a value is measured to its number: power from the flywheel, cadence from the crank, heart rate from the arm band. Its bends have a radius of 8. Wires lie over the rider.
- The arm band moves with the arm. Its ring follows, its wire stays on its level, and a short soft piece beside the ring takes up the difference.
- **A dot is a reading.** Every reading that comes sends one dot along the wire, and nothing waits for it: the numbers and the heights of their lines change once a second, with the second that is recorded. Only the first number of a sensor is there at once, before the ride. All dots run at the same calm speed, 520 in a second, which is 2 s on the longest wire. So several are under way at once, and the room between two is the time between two readings: 260 for a trainer that sends twice a second, 520 for a strap that sends once, and a gap where a sensor stutters. The dots of the cadence set off 0.3 s after their reading and those of the heart rate 0.6 s, so that the three do not begin in one picture.
- **A dot follows the wire** as it is at that moment, also beside the target and then along the line over it. It is placed from the end of the wire, so the arm that moves at its beginning does not move it. On a pause the dots go on. None runs over the dashes of a wire that is cut.
- **Off the target.** When the power is off the target by 5 % or 5 W, whichever is larger, for 3 s, its wire comes in beside the line over the target: below it for too little and above it for too much, 3 for every per cent and 24 at most. For as long as that lasts the figure of the power is hollow: an outline 4 thick that lies inside the figure, so nothing moves and its colour stays. Hollow says that it is not what was asked, the wire says which way. Both change in the same picture. They go back when the power is within 3 % or 3 W for 1 s. The first 5 s of a step and after a pause are not judged, nor is the pause, nor a step without a target. No other figure is ever hollow.
- **A lost sensor.** After 5 s without a reading its wire is dashed and nearly dark, its number is two dashes, and "No signal 0:23" stands beside the number, where the trace was. Every sensor says it for itself. Where the time has no room it is in whole minutes.
- **A trainer that takes no target.** The ride goes on. When the trainer has not held the target for 3 s, words beside the power say so. "The trainer does not follow" is for one that gives no control or does not take the target: it may still hold the one before. "The trainer does not answer" is for one that is asked and says nothing while its readings go on: what it holds nobody knows, and it may be the target before. Both begin above the trace of the cadence and have one place, which no wire reaches: 16 over the highest that a wire off the target can come, as a figure stands over its own. "No signal" for the power stays on the row of the figure, because its wire is dashed on the line then. The target stays, because the rider can still hold it alone, and the figure of power is hollow by the usual rule.
- **No target.** In a step without a target the average of the step stands where the target was. The trainer gives the least load that it can.

## States of the ride

- **A trainer that is gone.** A ride that stands because the link to its trainer is gone says "Looking for your trainer" where a pause says what ends it, also before the first stroke, and has no "Go on", because nothing goes on before the trainer is back. As long as the trainer may hold a target of the app, the plate of [the test of a trainer](#the-test-of-a-trainer) stands in the place of the next step, "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it", from the first picture of the pause until the trainer has confirmed a target again or has let go.
- **Ready.** A ride begins with the first pedal stroke, on the simulator by itself. Until then "Ready" and "Pedal to begin" stand at the top left, where a pause has its words, and what the plan asks is quiet as on a pause. The rider sits still in full light, and the sensors say what they say. There are no keys, and nothing is recorded; Escape goes back. The trainer holds the least that it can until then, and from the first stroke on the target comes in over five seconds, as it does after a pause. The screen names all of it from the beginning, and says nothing of a miss in these seconds.
- **The beginning.** Until the first stroke and for ten seconds after it a line over the workout says how to pause, in the row where time and work stand. Those are still at the left margin then.
- **Not saved.** As long as the ride cannot be written down, "This ride is not being saved. You can try again at the end." stands quietly at the top left, and on a pause its first half behind the words there. The ride goes on. Every 30 s the app tries again by itself, and once it works the whole ride is there from its first second, and the words go.
- **A ramp says so.** A small straight stroke, as high as the capitals beside it, stands after "Target" while the step under way is a ramp and before "Next" when the next one is. It goes up or down as the target does. The figure under "Target" is that of this second, and that of the next step the one with which it begins. A level step has no sign.
- **The last ten seconds of a step.** The next step stands on an ivory plate. Nothing flashes at the change: the plate comes, and it goes.
- **Pause.** Space, a click anywhere, though not in the half second after [the open question](#the-question) has gone, or pedals that stand still for 3 s. A trainer that smooths its cadence says for seconds after they have stopped that they still turn, and then 0: the pause comes with that 0, as the seconds without power before it count. One that never says 0 gets a pause after 8 s without power, and only while its cadence does not change and the wheel slows down under a target. Sooner would be wrong: after a sprint a heavy wheel runs ahead of the legs for seconds, and some trainers repeat the last cadence as long as there is no power. The legs of the rider on the screen stand still with the power, without waiting for either. "Paused" at the top left says next to it what ends it: "Pedal to go on", or "Press Space to go on" as long as the pedals turn on a pause made by hand. The upright goes, because time stands still, and what the plan asks turns quiet. The rider steps back to 22 % of the usual brightness. The sensors, their wires and their traces stay live. The words between the picture and the workout say how the ride has been so far: weighted power, intensity, work and load. The keys stand where the workout has its lower part, so the graph makes room for them and stays the same picture, only lower. Its ground is 16 over the keys, the highest target stays where it is, or 100 % where none is higher, and every height between is 176/280 of what it was: the blocks, the ridden line and the ring alike. Widths, gaps, corners and the weight of the line do not change, and neither does the ruler. Nothing is cut off, because a pause is where the workout is made harder or easier, and there its heights have to be true. It is lower, and high again, in one picture with the keys. The ring, its tick and the present block stay.

  ![A pause: the same graph, lower, with the keys under it](design/pause-blocks.png)

- **The mouse pointer** goes when the mouse has rested for 2 s, because after a click on "Start" it would lie on the workout until the end. It is there again with the first move, and always where there is something to click: on a pause, under [the open question](#the-question), on the start screen, on the questions of the trainer check and on the summary. The ride of the trainer check hides it in the same way.
- **A skipped step** leaves a gap in the ridden line. Its block stays.
- **Slow cranks.** Below 50 turns a minute for more than 1 s the rider stands up, on an easy step as well, and sits down again from 58 for 3 s: nobody grinds along in the saddle. It is the cadence of the last second which counts here, and neither the plan nor the mean of three seconds on the screen. Whoever slows down by more than 7 turns in this second is about to stop and stays in the saddle. The first 10 s after the start and after a pause do not count.
- **The end.** In the last six seconds of the workout the rider sits up, whatever is asked. With the last second everything but the workout goes in one picture, and the blocks and the ridden line set off into the summary. A ride that is ended by hand goes there the same way.

## Keys

- Filled means press, an outline means hold. What cannot be taken back, skipping a step and ending the ride, has to be held for 1.5 s: the key fills from the left, and empties again when it is let go early.
- A key is 72 high and 250 wide with round ends, and wider only if its word would come nearer than 18 to its ends. Under the pointer, or when the keyboard is on it, it has a ring around it; a key that comes under a pointer at rest, as after a click, has it when the pointer moves again. A pressed key gets smaller by 4 on every side.
- **One ring at a time.** It is with the hand that was used last. After a key the pointer has none until it moves, and after a move the keyboard has none until the next key; it is still where it was. A key that waits has none at all.
- On the keyboard: Tab goes through everything that can be pressed, and Enter and Space press it. On the ride Space is the pause wherever the keyboard is. A row of cards is one stop, with a frame around the card in hand like that of a day in the calendar, and the arrows go on inside. The curve of the progress is one stop too. Its ring is around the words above it, "Best 20 min ← →", and is that of a place in the top row; around the curve there is nothing. On the row of today either key puts the first card in front. Then Enter starts it, as everywhere on that screen, and Space gives it back. Cmd and 1 to 4, on other systems Ctrl, go to Today, Calendar, Progress and Settings, and Escape goes one step back.
- Any key ends the title; Enter starts, the left and right arrows change the workout and Escape goes back to that of today; R takes a workout of one's own out of the library or puts it back; Space pauses and goes on, S held skips the step, E held ends the ride, − and + change the scale by 1 %. S, E, − and + work on a pause only. Before the first pedal stroke Escape goes back. On the summary Enter and Escape are "Done", F shows the file, and the digits say how hard it was, 0 for 10.
- In the calendar the arrows go from day to day and from week to week, Page Up and Page Down turn the page, T is today, Enter is the ivory key and R takes the workout away or puts it back. On the progress the left and right arrows go from time to time. On both Escape leads to Today.
- In [the test of a trainer](#the-test-of-a-trainer) any key stops it while it runs; Y and N answer its questions, and R shows its report.
- F11, on a Mac Ctrl, Cmd and F, change between [full screen](#full-screen) and a window, on every screen.
- **On another layout.** A Latin letter is where the layout has it, so on AZERTY and QWERTZ nobody has to look for a key under another letter. A layout of another script has no such letter, and there the place counts: у is E on a Russian keyboard, and Cmd and щ open a file. Where the app waits for a digit the place in the upper row counts too, because on AZERTY it writes digits only with Shift: Cmd and & lead to Today, and & in the summary is 1. The ride waits for no digit, so there − and + are signs wherever a layout has them. All this can be done because no field takes a text, only numbers.
- Cmd and O, on other systems Ctrl and O, open a file on every screen but the ride and what belongs to it.

## The first screen

The workout of today is the whole screen: its line in the accent over the ruler, its name in the second largest size and the key that starts it. In front stands what is planned for today. If nothing is, or it has been ridden, it is the next workout that is planned. If nothing is planned at all it is the workout that was ridden last, and before the first ride a light one, "Tempo 3 × 4 min".

A line at the left, under the ruler, says why this one is in front: "Planned for today", "Done for today · next on Saturday", "Next on Saturday" or "Last ridden on Thursday". A day that is more than six days away has its date, "Next on 1 Jan". Before the first ride there is no such line, and none for another workout that is put in front.

Under the line stand three other ways to ride today, each with the reason for it: shorter, easier, or an easy day. They come from the open library: the same kind of work in about three quarters of the time, the next easier kind in the same time, and half an hour of recovery. Each of them is what its word says: a shorter one is shorter, an easier one has less load, and an easy day has less load and is no longer. What there is not leaves no gap, the others move up. A click on a card, or the left and right arrows, puts it in front: its card turns to the accent, the large line, the numbers and the name are its own, and "Start" begins it. Another click on it, Escape or "Today" in the top row brings the workout of today back.

**Names.** A workout of the library is called by its kind and how it is built, "Threshold 3 × 9 min"; how that is composed is in [`docs/workouts.md`](workouts.md). Nothing is cut: a name that is too long takes the next smaller size on the same baseline, 64 instead of 104 below and 20 instead of 28 on a card. It is measured in bold, so being in front does not change its size. Two cards have at least 24 between their names. Only the name of a rider's own workout may still end in "…".

**How it is ridden** stands before the numbers of the workout in front, where its name does not say it: "Steady", "Rising", "Waves", "Surges", "Over-under", "Hard start" or "Steps up". Short efforts such as 30/30, seconds and two kinds of work in one say it in their names, and a file of one's own has no such word.

**Looking for another workout** happens on the same screen. "231 others" fills the row of cards with the whole library, from easy to hard, with the workout in front in the middle of it, so nothing on the large line changes. Over the cards is a row of words, five lengths and eight kinds, and "Yours" before the kinds if there is one. A click on one shows only such workouts, a second click ends that. A word that would leave nothing, together with what is chosen, is quiet and cannot be pressed. So there is always a card. When one kind is chosen, the cards leave its name out.

- The arrows go from card to card and take the row along, Page Up and Page Down go on by one row of cards, Home and End to the first and the last, a click picks one, and a wheel or two fingers move the row. A card that crosses the margin is quiet: there are more. The row does not glide, it is there at once: a step takes 4 ms, with all 232 workouts in it.
- Under its name a card says how it is ridden and its load, "Rising · load 99", so two workouts of one name can be told apart. For this second line the words and the cards stand 12 higher here than the three cards of today.
- A small line is at most 66 high, and here so high that it stays 6 clear of the ring around a word. One that would go higher is drawn lower, like a large one that would be too high.
- The last length, "90+", takes everything from 90 minutes on. In a kind the cards go by load and then by name.

**One's own workouts.** A `.zwo`, `.erg` or `.mrc` file can be opened in three ways: with the small key "Open a file" beside the count in the library, with Cmd or Ctrl and O, and by dropping it anywhere on the window. The app keeps a copy, so the workout stays when the file goes, and the same workout is never there twice. None of it works from "Start" until the summary is closed: a file that is dropped on a ride does nothing.

- **One file** is in front at once, ready for "Start", and the line under the ruler says "From your file" or "You have this one already". Under it stands one card, "Today", with the workout of today: a click on it, the right arrow and Escape bring that back. The three other ways to ride are not there, because they are shorter or easier than the workout of today and not than this one. **Several** open the library on "Yours". In the library for a day of the calendar one file is in front there.
- **"Yours"** is the first of the kinds in the row of words, and only there when it holds something. The rider's own stand before the open library, by name. All else is as for every workout: they are found by length, planned, scaled and ridden. Only "Shorter", "Easier" and "Easy day" are never one of them.
- **At the foot,** left under the name and in the colour of labels, one line says what the file asks for and the app does not follow: "Its text and cadence are not shown. In free parts the trainer gives the least load", and of these two only what is true of the file. For a file in watts it says how it came to the rider: "Written for a threshold of 250 W, scaled to yours of 270 W" where the file names one, and "Its watts stay as they are, whatever your threshold" where it does not. A file with nothing of the kind has no line. Where there is no room the same is said in short, "No text, no cadence".
- **Something is wrong.** The same place says what, and which files open: "notes.txt is no workout file. Take a Pull opens .zwo, .erg and .mrc", "hills.zwo has a mistake in line 12: …", or "hills.zwo is too large for a workout. Files up to 1 MB open". There is no alert. The words stay until the rider goes on. If the copy cannot be written, the workout is there "only until you close the app", with the reason.
- **"Remove"** stands beside "Open a file" when one of one's own is in front in the library. It takes the copy out of the app, and the calendar no longer has it. Until the rider goes on the key is "Undo". The file that it came from is never touched, and a ride of it keeps its steps.
- **Files over the window.** Where they can be dropped, everything else goes, and the window has an outline inside its edge, because an outline is a vessel: "Drop to open". If none of them is a workout there is no outline, and the words are "No workout file".
- **Names from files** are somebody else's text: one line, cut to its place, without control characters. A name that is cut ends in "…". They are never recorded with a ride.

Under Wayland the window hears of no files, because the library for windows does not know them there yet; the key and Ctrl and O work.

**For another day.** "Change" and "Add workout" in the calendar open the same screen with the whole library. "Calendar" is bold in the row of places, and there is no "Start": the ivory key puts the workout in front on the day, "Put on Saturday", or from a week ahead "Put on 30 Dec", and the other key and Escape go back to the calendar. If a workout is on the day already, it is in front. For an empty day it is the first of the library.

Between the name of the app and the sensors stand the places of the app: Today, Calendar, Progress and Settings. Where one is stands in bold ivory, the rest in the colour of labels, and the same row on every other screen is the way back. Each word has room for its bold form, so none of them moves from screen to screen. On the simulator there are no sensors in this row, and the places stand at its right end.

**A newer version** of the app stands at the top right, over the sensors, until the rider has answered: see [A newer version](#that-there-is-one). Nothing else on the screen moves for it.

"Start" takes everything away but the line and the ruler. These two go to their places on the ride screen, and on the way the line fades out while the blocks fade in under it, both at the same place and scale in every picture. Then the ride is there, or, where the trainer still sleeps or something is to be asked, the screen for that: then both go to the lower graph over its keys on the same way. Line and blocks are worked out anew for every picture, so their corners stay round and the line keeps its weight. A plan that waits is a drawing; from "Start" on it is ground to ride on.

## The title

The app opens with the four dots of its name. They are the riders of a paceline, the one in the accent is in the wind, and they leave the first screen behind them. There are two films. The whole one is shown on the first launch only and takes 3.5 s:

- **The crank.** The ticks of the ruler stand in a circle and the dots are the crank in it, turning.
- **The wheel.** The circle opens and rolls out into the ruler. The row rides on it to the right, the last rider goes to the front, and the front changes to the accent.
- **The workout.** The row leaves on the right and comes back on the left, now over the workout of today. Its line comes into being behind the leader. Whatever else is on the first screen is uncovered from left to right as the leader passes, and each key grows out of a dot.
- **The name.** The row leaves on the right once more, comes in at the top, leaves "take a pull" behind it and stops as the four dots beside it.

The short film is the last two of these in 1.2 s, and every later launch has that one. The app notes in its own settings that it has shown the whole one; where these cannot be read it shows the short one.

- **The last picture is the first screen,** pixel for pixel. Nothing is faded over and nothing jumps.
- **Any key and any click ends it at once.** A key that means something on the first screen does it too: Enter starts the ride.
- **The dots never touch.** They are 24 wide and their middles never come nearer than 25, on none of the 232 workouts and in no width of the window. A gap between two efforts that is too narrow for them they pass over, so they ride over the crests of a 30/30 workout and not down into every gap. The line itself is drawn as it is.
- **The way is measured in effort.** A pixel on a high level of the line costs more than one on a low level, so the row slows down where the work is. The whole workout costs the same whatever it is, so the film is always equally long.
- The speeds and moments of the film are in `crates/gui/src/title`. All places come from the layout, and the row crosses the real edges of a window that is wider than the design.

## The summary

Everything but the workout and its ruler goes at once, and these two rise to the places they have on the first screen: the way in, backwards. Then the rest is there.

- **The workout** is that of the ride screen: the ridden line over the blocks. What was never ridden has its blocks and no line. No block is lighter than the others and there is no ring, because nothing goes on.
- **Heart rate** is a thin line of its own under the ruler, on the same time. Its band goes from the lowest to the highest reading of the ride, both rounded out to tens, so it says when the heart worked and not how high. It has the columns of the ridden line above it, and is drawn as that is. The mean stands below in coral. Where there was no signal there is no line. Without any signal a dashed wire is there instead, and the words say so.
- **The maximum heart rate.** After a ride with a heart rate, as long as the settings have no maximum heart rate, the row of the heart rate asks for it behind the mean: "Maximum heart rate?", the number with its − and + as in the settings, and under it in small type "Heart rate zones need it. A guess will do". Nobody has to answer. The first press gives 180. The number is kept at once and can be put right until the page is left, and the zones are there from the next ride on. What is not touched is not stored, and is asked again after the next ride. While the number is typed no digit is an effort, and Enter takes the number and does not leave the page. A ride on the simulator does not ask.
- **The numbers** are weighted power, intensity, work and load, as on a pause.
- **Effort.** Ten numbers ask how hard it was, and a word says what the chosen one means. The same number again takes the answer back. Nobody has to answer. The answer is kept with the ride at once.
- **What ended it.** Only a ride that did not go to plan is asked one thing more, at the right end of the same row and in the same type: "What ended it?", with "Too hard", "Off day", "No time", "Unwell", "Gear" and "Other". One that was ridden to its end, but with a hard step that was not held or easier than it began, is asked "What got in the way?", with the same words but "No time". It works like the effort, with keys of the same height: one word at most, another one instead of it, the same again takes it back, and nobody has to answer. No key moves for it, and none moves when a word is chosen. Tab goes to the words; they have no keys of their own. The row has no room for what the numbers of the effort mean as well, so beside a question that is said only while the pointer or the keyboard is on them, in the place of "What ended it?". A ride that went well has no question, and that is also one that was ended in its cool-down with everything held.
- **The headline** is the one thing the ride was for: "3 of 3 sets held", and in a workout with fewer than two sets "58 of 60 min held". When a set or a minute counts as held is in [`docs/dataset.md`](dataset.md). A ride that was ended before there was anything to count says "Ended at 0:40": before the first hard step was over, or in the first minute of a workout without sets. A ride without any target says how long it was.
- Over the headline stand the name of the workout, its day and, where it was cut short, when. A ride that went to its end says how long it was, unless its name or the headline does. Over the keys stands where the file of the ride is, one that other programs can read, and "Show file" shows it in the file manager. If it is no longer there, or could not be written, the words there turn to ivory and say so, and the key writes it again. The ride itself is safe in the store of the app either way.
- "Done" leads to the first screen, with this workout in front, or back to the calendar if the summary was opened from there.

A ride is stored second by second while it is ridden, so the summary only has to say what has become of it. The file for other programs is written beside the pictures, in a moment; the calendar, the progress and the first screen know the ride at once. Over the keys stands what is true:

- "On this computer: Rides/2026-12-23 Threshold 3x9 min.fit" once the file is there, on Windows with the slash that it has there. A ride on the simulator says so in the name: "Rides/2026-12-23 Simulated Threshold 3x9 min.fit".
- "Under a minute, not kept" after a ride with less than 60 s of riding. "Show file" waits then, there is no row of effort, and the first screen is as it was before the ride.
- "The file was not written", with "Try again", if the ride or its file could not be stored. The key stores all of it once more. A ride that is stored nowhere is not left without a question: "Done" tries once more too, and if that fails the system asks, "Try again" or "Go on without the ride".
- "3 s could not be read" in place of the name of the file, if seconds of an old ride are damaged. In the line of the ride they are a gap, and everything else is told of what is left.
- "A demonstration, not stored" on the ride of the script, which is there for pictures only.

**A trainer that may still brake.** If the trainer did not confirm that it let go, or if its link went under load and it was not reached again, "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it" stands in ivory on the row of the effort, over the words about the file and as small as they are. It comes as soon as that is known, and at the latest 3 s after the trainer was asked to let go, or 4 s if it still owed an answer to a target then. The app goes on asking then. It goes when the trainer has confirmed that it let go, or when the next ride has it under control. Its link is closed then, because many a trainer lets go only without one, and for 10 s it counts as lost: nothing in the app links to it before, so that the system has ended the old link for certain. As long as it is linked and no ride has it, the app asks it again by itself, with pauses of 2 to 10 s, and whoever closes the window has it asked at once. After two minutes another app may be using it: from then on only a trainer that has left every question without an answer is asked, and the words stay. One that another app has taken over is left alone. They stay as well when the trainer is forgotten or replaced by another one. An hour after the ride they go: nobody sits on that load any more then, and whoever rides next gets the load of the app. Whether a trainer lets go by itself after some time, nobody has measured. As long as it is there the question what ended the ride is not: it has the same place and is less urgent. The summary of an old ride does not say it.

The app does not forget it when it is closed: it is in `doubt.json` in the folder of the app, and `takeapull ride`, `takeapull check` and `takeapull erg` read and write the same file. A load is written there with its first target, so the next start knows of it too if the app was killed or the battery was empty in the middle of a ride or a test. Nobody knows when that was, so the two minutes and the hour begin with that start, and after a day nothing is said. As long as a program lives, another one hears nothing of its load and leaves its trainer alone. The next start goes on with it, whichever of them it is. The words are there from the first picture on: on the first screen in the line at the foot, before anything that is said there of a file, and on the screen on which the trainer wakes up at the right over the workout, before the hint and before the words about a folder that cannot be used. A long name of a workout is cut there. For the first 10 s nothing links to that trainer, as above, and the two minutes and the hour count from where they began. After a test of the trainer the app asks "Do the pedals turn freely?". A yes ends the words about that trainer everywhere, in the file as well: legs that have tried it count more than a missing confirmation. Any other answer changes nothing. The next ride or test begins anew. The simulator has a doubt of its own, which no real trainer is warned of.

A ride ends in the same way when the window is closed in it. The window stays until the trainer has confirmed that it let go, usually for 0.2 to 0.3 s, so that nobody pushes against a brake without anything to see. If the trainer is silent, that takes 3 s, and up to 10 s if it takes what is written to it and never confirms it: the numbers stand still at the last second, the rider goes on pedalling, no key does anything and closing the window once more changes nothing. After 1 s "Letting go of the trainer" stands where "The trainer does not answer" would, and the numbers of the ride turn quiet, those of the sensors as well. The upright through "now" goes as on a pause, and so does everything that says how to go on. Then the window goes, and the alert comes at once, see "What the system says". The link is closed and the ride is stored behind that, and the program ends after it. Ctrl+C in the terminal and a terminal that is closed do the same. So do a computer that is switched off and a rider who logs out: Windows and Linux are asked to wait for the trainer, and they do for about 5 s. That is enough for a trainer that answers. After a silent one the next start warns, as after a crash. On "Quit" and at the end of the session macOS gives the program no more time to draw, and the window keeps its last picture until then. The trainer always comes first. It never waits for the disk, neither at the end of a ride nor when the window is closed, and a folder that hangs holds up the end of the program for some seconds only. It does not wait for a picture either: on a graphics card that takes a second for one, the simulated trainer let go 0.16 s after the window was closed. A ride that a crash has cut off is closed and kept at the next start, without a question, if a minute of it was ridden. A shorter one, and one that cannot be read, stays in the folder as it is and is not shown: a start removes nothing. If a crash has left one ride in two parts, because it was just being written once more, the longer part is the ride. The other stays in the folder and is not shown either.

## The calendar

Five weeks of small lines, and the day in hand where the first screen has its workout. The lines are the whole information: how long, how hard, of what kind, and whether it was ridden.

- **A line** has the same scale on every day, 200 wide for two hours, so a long ride is long. One that is longer fills the 200, and its time stands after the date. Ridden is the accent over the nearly dark plan, planned is ivory, and what was planned and not ridden is quiet from the next day on. Nothing is red, and nothing counts the days without a ride.
- **The page** is three weeks behind, this one and one ahead, and it follows the day in hand. Before the first ride or plan there is nothing to see, so nobody gets there, and a new rider begins with this week and four ahead. Two round keys over it, and Page Up and Page Down, go on by four weeks, so one row stays where one can find it; the earlier one waits where nothing lies before. A wheel or two fingers move the page by single weeks.
- **The dates** have their month on the first of it and in the first cell. The first of January has its year, "1 Jan 2027", and so has the first cell of a page in another year. The ring of today stands after its number, which keeps the column.
- **It opens** on the next day for which something is planned, today included, and otherwise on today. A click takes a day in hand, and a second click on it leads where its ivory key leads: to the summary of the ride, or to the library. It never changes the plan.
- **The keys** are what can be done with the day. A planned one has "Change" and "Remove", a ride has "Open", which leads to its summary, an empty day has "Add workout". What was not ridden has "Remove" and "Put on today", which takes the workout off its day and puts it on today, in the place of what was planned there. If something is, the row of facts says so before the press: "Fri 11 Dec · not ridden · replaces Tempo 3 × 4 min". An empty day that is over has no key.
- **"Remove" and "Put on today" do not ask.** They work at once, and until another day is in hand the quiet key says "Undo" and brings back everything that was there.
- **A ride takes the place of the plan** of its day, whatever was ridden. Only today, something else that is still planned stays beside it.
- **Two on one day.** The date says so, "3 · 2 rides", or "23 · 2" for a ride and a plan, in the place of the time of a long one. The cell shows the harder one, by its load. The day opens on the first of them. Under the page stands "1 of 2". A click on the day goes to the next one, and the left and right arrows go through them before they leave the day; Enter opens the one in hand.
- **The plan of a ride** is the one that was asked in the end, with every change of the scale that the rider made on the way.

What is planned is in `schedule.json` and the answers are with their rides, all in the folder of the app; what they hold is in [`docs/dataset.md`](dataset.md). The day is that of the clock of the computer, and it changes at midnight while the calendar or the first screen is there.

## Until the trainer wakes up

A trainer sleeps until its pedals turn. So the first launch asks for the one thing that somebody does anyway: "Turn the pedals". The screen is the ride before its first second. Everything stands where the ride has it, and "Start" only puts the words and the keys away. So the workout is a row of blocks here already, as low over its keys as on a pause: from "Start" on the first screen to the end of the ride it is never a line again.

- **Asleep.** All wires are dashed, no block is lit and "Start" waits. In place of the numbers stands what there is to say of a sensor: "Asleep", "From the trainer", and for the heart rate "Optional". After 30 s the line under the headline says "Check its plug. Is another app open?"
- **A trainer that may still brake.** Then the headline is "Try the pedals" and the line under it "If they turn freely, keep turning". Beside the sentence about the brake that is one thing to do and what decides it, where "Turn the pedals" would be an order against the other one.
- **Where the pedals do not help** the headline says what does, with one line under it and at most one small key. Whoever may have no trainer finds a second one there, see [The simulator](#the-simulator).

  | headline | when | key |
  |---|---|---|
  | "Choose a trainer" | the pedals of two trainers turn, or the one in use was forgotten | "Show the list" opens the settings with the list of the trainers. A press on one of them, or "Done", leads back here |
  | "Trainer in use?" | it is on the air and does not let itself be connected, so another app may have it | none |
  | "Bluetooth is off" | | "Open System Settings" |
  | "Allow Bluetooth" | the system does not let the app use it; the line says where that is changed | "Open System Settings" |
  | "There is no Bluetooth" | this computer has none | none |

  The app asks the system every 3 s whether Bluetooth is there and allowed, and goes on by itself. Whether macOS tells a running app of a new permission has not been tried yet. Without Bluetooth nothing is called asleep: in place of the word stands the name of the trainer, or "Not found yet". A trainer that is linked to another app may also stay silent, and then nobody can tell it from one that sleeps.
- **Awake.** In one picture the wires, the numbers and "Start" take their colours, the block with which the ride begins becomes lighter, and the clock and the next step stand there as they do on a pause. From then on the readings run along the wires and the rider pedals, beginning where the crank stood. If the trainer falls asleep again, the first picture is back.
- **The threshold power** is there as a guess, 200 W, and the keys change it by five. "Start" on this screen takes it as it stands. Two lines under it say what it is and that a guess will do; who has a threshold power already sees only the number. Everything else has a value already, so there is nothing more to ask.
- **The question of the system.** When the app is opened for the first time, macOS asks whether it may use Bluetooth. The app comes near Bluetooth only once its window is in front and has the keys, or after 2 s, so the question lies over the window and does not come before it. Until somebody has answered, the screen asks for the pedals as usual.
- **The sensors.** The trainer whose pedals turn is taken. A strap is taken if it is the only one that answers for 3 s. If there are more, none is, and the settings have the list. After "Forget" none is taken by itself until the app is opened again. As long as this screen is open the app looks for the trainer without a rest. A ride without a strap has a dashed wire and "– –" for the heart rate, and no word about a lost signal.
- **The first ride** is "Tempo 3 × 4 min", half an hour. If the library does not have it, it is the lightest tempo workout. On the simulator another one comes before it, see [the show ride](#the-show-ride).
- **"Look around"** leads to the first screen, with everything that is known so far. The guess is not taken by that: until the threshold power is changed, here or in the settings, or taken with "Start" on this screen, "Start" on the first screen leads back here.

The same screen is there whenever there is something to say or to ask before a ride, with the chosen workout, the name of the trainer, and "Today" to go back. Otherwise "Start" leads straight into the ride. It is there

- when the trainer does not answer;
- as long as nobody has set or taken a threshold power, however many rides there are and whether the trainer is awake or not. Settings that cannot be read are such a case too;
- when no ride can be saved. In place of "Too hard or too easy? Scale it on pause" stands in ivory "Rides cannot be saved" and why, in a few words: "the disk is full", "their folder is locked", "their folder is not there", "their folder does not answer" or "their folder cannot be used". "Start" works all the same. The app looks again every 3 s, and the words go when it can;
- when the workout asks for more than the app lets a trainer hold, which is two and a half times the threshold power and 400 W at least. "This workout cannot be ridden" stands in smaller letters where the clock is, with the reason under it: "It asks for 810 W, and 675 W is the most". "Start" waits, and "Today" is the way back.

The title leads into it. The film is the same, but only the line and the name of the workout are there at its end. Then the name goes, the line and the ruler take the way of "Start", on which the line becomes the blocks, and the sleeping machine is there. A key or a click during the film goes to that end, and begins no ride.

This is how the app opens as long as nobody has ridden, or has set or taken a threshold power.

## The simulator

Somebody without a trainer can ride here too: a simulated rider sits on a simulated trainer, and everything else is the app as it is. The app is opened anew for it, in a window that takes the place of this one. Nothing in a window ever turns from real into simulated or back.

- **"Try without a trainer"** is a small key under the headline, where the eye reads what to do and cannot do it. It speaks of the one who reads it. That the ride is simulated is said by the next screen. Where "Open System Settings" stands there already, it is 48 lower: the way to a trainer comes first. It is not in the row of "Look around" and "Start", because these two go on with this screen and it leaves it.
- **When.** Only on the screen that waits for the trainer, as long as nobody has ridden and no trainer is known, and only while the trainer sleeps or Bluetooth is off, not allowed or not there. It goes in the picture in which a trainer wakes up. "Choose a trainer" and "Trainer in use?" are said to somebody who has one, so it is not there either. Whoever has ridden here has a trainer that sleeps now and then, and a key that has nothing to say every day would not be quiet.
- **What goes along:** the workout, if somebody has chosen or planned one, who rides, the threshold power if somebody has set one, and the size and place of the window and whether it fills the screen. There is no title. What is changed on the simulator stays there: it has a folder of its own for its rides and settings, and no ride in it is ever donated.
- **"Simulated"** stands behind the name of the app, in the colour of labels, on every screen that has the name. A ride has no name of the app, so there the word is at the same edge at the top left, in the place of the words of a pause. On a pause and before the first stroke it stands behind these. If the ride cannot be written down, it says "Simulated · not being saved". It is as large as the other labels, and so it can be read from the saddle. The title of the window says it too.
- **"Use my trainer"** is the way back, a small key beside that word. It is on every screen but the ride, which nobody should leave by a slip. The workout and the rider do not come back.
- **The top row** has no sensors then, because nobody has to look after what is made up. The places of the app stand at the right end in their stead.
- **Nobody has to turn the pedals.** The simulated trainer and strap are known and awake, so "Start" is ready at once. "Ready" says "It begins by itself" in place of "Pedal to begin", and the line at the beginning of a ride does not tell anybody to stop pedalling. The name of the trainer is not said on the screen before a ride: the word at the top says it already.
- **Bluetooth** is not touched by that window: no search, and no question of the system. Neither does it ask for a newer version.

**From one window to the other.** The key waits, "Start" waits, and the app starts itself as another program. That one says when its first picture is there, and that picture is whole: the rider is in it, and so are the first numbers of a simulated trainer and its strap. Until then the old window stands as it was, and one that fills the screen has no menu over it. On a Mac the new window comes forward before that and is transparent until its picture is there, because nothing is drawn behind a window that fills the screen; whoever has gone to another program meanwhile is left there. A question of the system about Bluetooth waits for the picture too. Then the old window closes, in its usual way: the trainer is let go first, and whatever is asked at the end of a ride is asked. It waits until the new one lies over it, so that nobody sees the desktop between the two: a Mac says when that is so, and the old window waits up to two seconds for it, elsewhere half a second. If the old window is closed meanwhile, the other one does not come.

### The show ride

Whoever comes to the simulator wants to see what a ride is like, and does not sit through eight minutes of warm-up for it. So the first one there is "Two sprints", five minutes long: "First ride: Two sprints · 5 min". In the first 90 seconds something new happens in every quarter of a minute.

| time | target, % of the threshold | what one sees |
|---|---|---|
| 0:00 | 65 | The legs begin, the numbers and the wires come to life, and the heart rate begins to climb. At 0:20 the next step gets its ivory plate |
| 0:30 | 160 | Sprint 1 of 2: the rider stands up, and the cadence goes from 85 to 100 |
| 0:45 | 45 | Back into the saddle. The heart rate goes on rising for some seconds. At 0:53 the hands go to the tops, and it falls |
| 1:15 | 65 | Easy riding, hands on the hoods |
| 2:00 | 50 | A rest, on the tops again |
| 2:45 | 90 | The hands go down to the drops |
| 3:15 | 180 | Sprint 2 of 2, longer and harder |
| 3:35 | 58 | Cool-down on the tops, to 5:00 |

- **It looks the same for everybody.** The rider changes the grip by the target, as a share of the threshold power, so it happens at the same seconds whatever that power is. The tests go through every one from 80 to 450 W.
- **What one sees is what the simulated devices send.** The window makes nothing up for this ride. The simulated legs and heart are judgement, not measured: the cadence rises in a sprint, and the heart rate comes some seconds after the effort.
- **The summary** says "2 of 2 sets held". Between the sprints lie two minutes at 65 % or less, so they count as two sets, and the workout has the kind "sprint", so nothing else counts as one.
- **When.** It is in front on the simulator until a ride is kept there, unless a workout came along or is planned. After that the first screen goes on with "Tempo 3 × 4 min" and the library, as it does for somebody who has just begun on a trainer.
- **Again, or for a friend.** On the simulator it is always the first card behind "232 others", so the key Home leads to it, and "Sprint" finds it. In the place where a workout of the library says how it is ridden, it says "Demo": "Demo · load 7". That tells it from training without anything new on the screen. After it the workout that was in front before is in front again, now and when the app opens the next time, because a demo is not where somebody goes on.
- **The count.** On the simulator the key says "232 others" whatever is in front: the library beside the show ride, or the show ride and the 231 other workouts. Over the cards stands "233 of 233". With a trainer the show ride is not there, and it is "231 others" and "232 of 232" as always. Workouts of the rider's own come on top of that in both.
- **Broken off.** A ride under a minute is not kept, so it changes nothing here either, and the show ride is still in front. After a minute the first sprint is over: that ride is kept and is in the calendar, and the show ride has done its work.
- **It is not in the library.** With a trainer nobody meets it, and it cannot be planned: the list that puts a workout on a day does not have it, on the simulator either. It is written by hand in [`workouts/simulator/`](../workouts/simulator/), and CC0 as all our workouts.
- **The line of the cool-down** is flat at 58 % because it passes over the keys of the screen before the ride. Lower, it would run into them. Above 60 % the rider would not sit up.

### If no window comes

Within 20 s, or because something is wrong, the old one stays, and one line in ivory says so until the rider goes to another screen or presses the key again. There is no alert. Under the headline that line is "The simulator did not open", or "The simulator is already open" if somebody has it open. On the simulator it is "Did not open" or "Already open" beside "Use my trainer". Before a ride the rider is in the way there, and "The window for your trainer did not open" stands in the place of "Too hard or too easy? Scale it on pause".

## The test of a trainer

About three minutes on the bike show whether a trainer does what the app asks of it: it shows power, it brakes, it brakes harder, it keeps a load when the legs turn faster, it brakes again after a stop, and it is found again after the link was cut. The window is the first way to run the test, and `takeapull check` in a terminal is the second. Both say the same words, which are written down once, in `crates/ride/src/check`. How the test judges is in [`docs/how-the-check-decides.md`](how-the-check-decides.md).

- **Where it begins.** "Test my trainer" is a small key on the first screen, at the right under the next step: on the side where "Try without a trainer" stands for somebody who has none. It is there as soon as the trainer is awake, and it goes once the test has said "Works" or "Works in part" of that trainer. "Test" in the settings stays. It stands after "Change", where it takes no room from the name of the trainer. On the simulator the key says "Try the test".
- **Before it.** "Test your trainer" stands at the top right, with what the test is in three lines and, smaller, how it is stopped and that nothing is sent. If the trainer may still brake because of something before, the plate that says so stands in the place of the three lines for as long as that is true. At the left are the trainer and the one number that the rider chooses: a power that is easy, 100 W unless it is changed, between 50 and 110. The line under it says the highest load that will come and for how long: one and a half times that power, and never more than 150 W. The plan of the test is the line of a workout in the accent, and over it stand the names of its six parts: "No load", "Load on", "More load", "Less, then faster", "Stop, go" and "Reconnect".
- **One instruction.** While the test runs, the top right says what to do in the second largest size, "Keep the same rhythm", and under it why, in at most four lines of 40. At the left stand "Part 2 of 6" and the time that is left of it, and under them the cadence with its wire. The plan is quiet, the ring is on "now", and the name of the part under way is ivory and bold. "Testing" stands where a pause has its word, and there are no places of the app. When the instruction changes, the tone of a change of step is heard, without ticks before it, if "Step tones" is on.
- **No watts.** Neither the power nor the target is on the screen while the test runs, although the trainer sends the one and takes the other. The test asks for an even rhythm and not for a number, and the legs of a rider move the power far more than a trainer misses it: a figure beside a target would be read as a measure of the trainer, and the test is none. A trainer that sends speed and no cadence has "Speed" in that place, and "At least 31 km/h" where the faster part says "At least 103 rpm". The rider pedals at the cadence that is measured, and sits still without a reading.
- **Stopping it.** Any key and any click stop the test at once, and the top row says so beside "Testing" for as long as it is true. Four things do not count: a modifier alone, the keys of [full screen](#full-screen), a key that is held and repeats, and the key that has only woken the computer. After that one the row says "Press again: the computer slept", and when the window is not in front, where no key comes to it, "A click here stops it". When nobody knows what is on the brake that line is "A click ends the test, not the brake". Nothing stops the test in the first half second after "Start", so the second click of a double click does not. There is no load then.
- **A trainer that may still brake.** When nobody knows what is on the brake, because the link went under load or the trainer did not confirm that it let go, an ivory plate at the right says "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it", in bold and 40 high, so it is read from the saddle. It has the ivory of the plate of the next step in a ride. The top row says "A key ends the test, not the brake" then, because a key can promise no more than that.
- **Waiting.** A wait is not shown as a part. Until the pedals turn, "Waiting for the pedals" stands in place of the part, with the time that the app will wait. While the app looks for the trainer, the time after which it gives up is not counted down, because the rider can do nothing with it. Only "No signal 0:12" stands beside the cadence, as in a ride.
- **Questions.** At the end the test asks up to three things that only the rider knows: "Do the pedals turn freely?", "Did you change gear?" and "Did you turn the pedals?". The question stands where the instruction stood, and three keys answer it: "Yes" with Y, "No" with N and "Not sure" with Escape. The letters go by the place of their key, so they work on every layout. A click answers the first one, and whatever stands there right after the ride, only once the pointer has moved since it came: "Yes" is where "Start" was, and whoever clicks twice to stop the test has not turned the pedals. The key that sends a report waits for the pointer in the same way, because "Next page" was in its place. "Yes" to the first question ends the warning about the brake, on every screen and in the file that remembers it. After "No" the screen says first of all to stop pedalling and to unplug the trainer.
- **The result** is one word in the largest size under the name of the trainer, "Works", "Works in part", "Does not work", "Unclear" or "Not finished", and why, in at most three lines of 40. Under them is the plan once more, part by part. Where the trainer did what was asked, the line is in the accent and the name of the part is ivory and bold. Where it did not, or the ride does not show it, the line and the name are quiet, and a word in ivory under the name says what was seen: "Stayed off", "No answer", "Not found again", "Not clear". A part that was not tried is quiet all over. So a miss is told by a word and a weight and not by the colour alone. The names are as large as in the ride, and the words under them are 20, like labels: what matters of them is in the sentence above. In the terminal the parts are six lines under the reason, each with its name and the same word.
- **No curve.** The result does not draw the power that was ridden, neither in the window nor in the terminal. Over the plan it would be read as how exactly the trainer held its targets, and that is what the test does not measure. The numbers are in the report.
- **Getting off.** The bottom left of the result says what is known of the brake: "Your trainer says that it has let go. You can get off the bike". When it is not known, the plate stands at the right instead, and nothing tells the rider to get off.
- **Closing the window** during the test is as in a ride: the window stays until the trainer has let go, and nothing is asked and no result comes any more. The system says the sentence about the brake only if the trainer did not confirm and the screen has not said it already.
- **A trainer that could not be connected** has no verdict and no report. The word is "Not connected", the sentence says what may help, and the key is "Try again".
- **The report.** "Report" on the result shows all of it before anything is sent: three columns in 20, on as many pages as it needs. It is read at the keyboard and not from the saddle. "Nothing has been sent" stands beside its title, and over the keys stands what the key at the right will do: what GitHub gets, from which moment, and who can read it. For a trainer that does not name its model, the first line there says that the form will ask for it. That key is on the last page only and has no letter. After a page is turned it takes no press for half a second, because "Next page" stood in its place. "Send nothing" is Escape. The window writes no file: "Copy" puts the report on the clipboard. If no browser can be opened, the report stays, and the screen says which address to open by hand.
- **On the simulator** a simulated rider turns the pedals, no question is asked at the end, and the report cannot be sent: the screen says so in place of the key.
- **The keys.** Before the test Enter starts it and Escape goes back. On the result Enter is the ivory key, R shows the report, and Escape is "Done" where the ivory key is "Try again". After "Works", "Done" leads to where "Start" begins the ride; otherwise back to where the test was begun. "Start" of the test, and every key that comes after the ride, takes no press in the first half second of its page, so nobody answers or begins anything with a key that was meant for the page before.

## The settings

The ride screen at rest: at the end of every wire stands the sensor that sends the number, and where the target will stand, the threshold power it is made of. Everything works at once, and nothing has to be saved.

- **The machine and its rows** stand 48 lower than on the ride, as one piece, so that the row of places passes over the head of the rider. The rider sits still. "Her" and "Him" under the bike say who rides, and the change is there as soon as the other one is read.
- **A sensor** is changed where it stands. "Change" opens a list under its own wire: what answers nearby, each with what it measures now, so one's own strap is the one with one's own pulse. The strongest signal is first, three at most, and rows keep their places while the list is open. A press takes the sensor at once. "Forget" gives it up. For the trainer the list takes the place of the threshold power. The cadence always comes from the trainer, so nothing can be changed there.
- **What is not there** has a dashed wire, as on the ride, and an empty ring in the top row. Without a sensor the name says "None" and its key "Find". Without Bluetooth all keys of the sensors wait. The words say why, "Bluetooth is off", "Bluetooth is not allowed" or "There is no Bluetooth", and where the system can change it one more key leads there. On every other screen with the row of places the same words stand in place of the three sensors, and a click on them opens the settings. Here the three stay with empty rings, and the words stand once, beside the heart rate, where the key is. On Linux there is no key to the system, because no two of them agree on such a page.
- **The numbers.** − and + change them by one, and ten times a second while they are held. A click on the number, or Tab and Enter, lets it be typed: Enter takes it, Escape leaves it. The threshold power goes from 50 to 600 W and the maximum heart rate from 100 to 230 bpm. Rides that are over keep the threshold power they were ridden with.
- **A name that a device sends** has no words to cut it at. A long one is cut in the middle, with "…", and keeps its last six letters: two trainers of one make differ only there. In the list the numbers stand in one column under the keys, and the name has the room up to them.
- **Small keys**, 40 high, are for what belongs to one line of a screen and not to all of it. A key that waits has a quiet word and cannot be pressed.
- "Step tones" plays the tone of a change once when it is switched on, so one hears what one has chosen.
- "Full screen" says what the window does now, and [changes it](#full-screen).
- "Look for new versions" has neither "On" nor "Off" chosen until the rider has chosen one, here or in [the question](#the-question), and the sentence under it is "Nobody is asked until you choose." When it is on, the sentence says what that does: "Asks GitHub for the newest version, once a day at most. GitHub sees your internet address, as with any page." When it is off, the sentence is "Nobody is asked, and the app uses the internet for nothing else." As long as there is a newer version, "Version 0.2.0 is out" stands over the switch in ivory, with the key "What is new". See [A newer version](#a-newer-version).

At the left edge, on the line of that sentence and in the same small size, stands whose app it is and which version: "Take a Pull 0.1.0 by Nikita Chuguevskiy", in the colour of labels. No other place in the window says the version that is running.

Over "Show files" stands "Your rides are on this computer", or in ivory the same words as before a ride if they cannot be saved.

The threshold power, the maximum heart rate, the rider and the four switches are in `settings.json` in the folder of the app. So are the trainer and the strap in use, with the names they send, as soon as they change. The script writes none, and neither does the simulator where a real trainer or strap is remembered.

## A newer version

It is the only call that the app makes by itself, so it is as small as it can be, and it happens only after the rider has said yes.

### The question

Until then the app asks. "Look for new versions?" stands at the top right of the screen, in bold ivory on `question`, a pill 40 high. It is meant to be in the way a little: it is there at the first launch, on the first screen, on the calendar, the progress and the settings, while the trainer wakes up, on the ride, on a pause and on the summary, and only an answer takes it away. It does not blink, move or grow. It is not on the title, in the test of a trainer, on the simulator, which never looks, and where the settings cannot be read or written, because the next start would ask again.

- **Where.** It ends at the right margin, 8 from the top, over the sensors. On the ride it is on the row of the name of the step, and that name stands 22 before it. While the trainer wakes up it stands as high as on the ride and ends 32 before the large words: there it is clear of them and of the head of the rider. On the summary it is on the row of the logo. In full screen it stays 12 clear of the key to quit.
- **A click on it** opens a panel under it, 500 wide on `surface`: the question again, "Once a day at most, and never during a ride, the app asks GitHub for the newest version. GitHub sees your internet address, as with any page.", the keys "Yes" and "No", and "You can change it in the settings." The two keys are alike, because the app has no wish here. Enter chooses neither of them. Escape and a click beside the panel put it away without an answer, and the question stays. For half a second after that, and after an answer, nothing on the screen takes a click: the second one of a double click is still meant for the panel.
- **On a ride** none of these clicks is a pause, and the mouse pointer stays as long as the panel is open.
- **The answer** takes both away at once and for good. One given in the settings does the same. On a ride it is written down when the ride is over, because the ride never waits for the disk.

### That there is one

A newer version stands in the same place and looks the same: "Version 0.2.0 is out", in bold ivory on `question`. It is there from the moment when the app knows of it until the rider has answered, also on the next day and after the next start. It does not blink, and nothing moves for it.

- **Where.** On the first screen, the calendar, the progress and the settings, which are the screens on which the app may look. It is not on the title, while the trainer wakes up, on the settings on the way to a ride, on the ride, on a pause, on the summary or in the test of a trainer: there is nothing to do about it then. It is never there together with the question.
- **A click on it** opens the panel of the question with other words and two lines less: the version again, "The page on GitHub says what is new and has the download. The app installs nothing.", the keys "What is new" and "Skip it", and "It stays in the settings." These two keys are alike as well. Enter chooses neither of them. Escape and a click beside the panel put it away without an answer.
- **The answer** is "What is new", here or in the settings, which opens the page of the latest release in the browser, or "Skip it", which opens nothing. After either this version is not told of here again. The next one is.
- **The simulator** never looks, so it has nothing to tell of. To see it there, `--newer 9.0.0` lets the app do as if that version were out.

### The call

- **What is asked.** One request for the address of the latest release, `https://github.com/takeapull/takeapull/releases/latest`. GitHub answers with the address of the page of that release, and the end of it is the version. The page itself is not fetched. All that is said is this, the same for everybody:

  ```
  HEAD /takeapull/takeapull/releases/latest HTTP/1.1
  Host: github.com
  User-Agent: takeapull
  Connection: close
  ```

  There is no version, system, language, cookie or identifier in it, and the certificate of GitHub is checked without asking a third server. [privacy.md](privacy.md) says it in plain words for riders.
- **When.** Never before the rider has said yes. Then once a day at most, also when nothing came of it, and not before somebody has been on the first screen, the calendar, the progress or the settings for 10 s. It never happens from "Start" until the summary is closed: a request that is still under way when "Start" is pressed is broken off. The simulator, pictures, tests and the command line never ask.
- **What comes of it.** Without a network, without an answer after 8 s, and with an answer that names no version, nothing is said. Neither is a version that is only tried out, such as 0.2.0-rc.1. Nothing is fetched and nothing is replaced: "What is new" opens the page of the latest release in the browser.
- **What is kept** is in `newer.json` beside the settings: when the last look began, the version that it found, and the one that the rider has answered to. Where that cannot be written nobody is asked, and neither while the settings cannot be read, because nobody knows then what the rider has said.

## The progress

Two questions, on the sides that they have on the ride. On the left is what the rider gives: the best power for every time, these six weeks over the six before. On the right is what the body answers: the heart rate at the same power. The screen says how much it is and with what it is compared. It never says fitter, better or worse, and no colour does.

**Best power**

- **The curve** has the highest mean power that was ridden for a time, for 17 times from a minute to an hour. These six weeks, the one under way included, are in the accent and the six before them quiet behind it. A value is never lower than one for a longer time. The line comes down at an hour, and if nobody has ridden for so long it ends where nothing is known.
- **The ruler** has the minutes of the ride, closer and closer like on a slide rule, so twice the time is always as far. The long ticks are those with a number.
- **The time in hand** has the ring. It is 20 minutes when the screen opens, or the longest time that was ridden if that is shorter. The arrows and a click move it, and the figure and the sentence follow at once. "← →" behind the label says so.
- "The most you have shown, not the most you can" stands under it: nobody rides an all-out hour by chance.

**Heart rate at the same power**

- **The power** is the one that is ridden most, the median of all 30-second means of twelve weeks, to 5 W. What is within 15 W of it is the same.
- **A dot is a ride.** It is the mean heart rate of the seconds whose last three minutes were all at that power, because the heart needs that long to follow. Only the first 40 minutes of a workout count: later the heart goes faster at the same power, and long rides would look worse. A ride with less than four such minutes has no dot, and neither has one without a strap.
- **The line** has one level for every three weeks, the mean of their dots, and at least three of them. Otherwise it has a gap. The ring of now is at its end only if the last three weeks have their mean. A dot that touches the ring or the ground cleared around it is not drawn, because what is left of it would look like a crumb.
- **An older figure says so.** If the last three weeks have too few rides yet, the figure is the mean before them, and its label has a date in quiet: "Heart rate at 170 W · until 6 Dec", with the year if it is another one. The line then ends without the ring, and the dots after it stay.
- **The sentence** compares the last level with the first one, "6 fewer than in October". If the difference is not twice as large as chance would make it, it says "No clear change since October". If there is only one level it says of when that is.

**Before there is anything to show** the rulers and their names are there already, with a wire on which nothing comes, "– –" for the figures and the ride that will change that: "After your first ride", "After three steady rides with a heart-rate sensor". Either half does this for itself. After six weeks without a ride the left one says "After your next ride".

Everything is counted from the rides on this computer whenever the screen opens. Nothing of it is stored, and none of it is part of a donation.

## Motion

| what | how long |
|---|---|
| the dot of a reading on its wire | 520 in a second, 2 s on the longest wire |
| a line of what is measured going to a new height | 0.3 s |
| the short lines of cadence and heart rate travelling to the left | with time: 3.2 and 1.1 in a second |
| the title | 3.5 s on the first launch, 1.2 s after that |
| the rider stepping back on a pause, and coming again | 0.3 s |
| the line on its way from the first screen into the ride, becoming blocks, and the blocks on their way into the summary | 0.3 s |
| the swell of a crest going to a new place | 0.3 s, once it is a fifth of a bar away |
| a key that is held, filling | 1.5 s; it empties in 0.15 s |
| a change of the rider's position | about 0.6 to 5 s, see [`docs/figure.md`](figure.md) |

- The window draws 30 pictures a second while the rider moves, and 60 while the title runs. The next picture is begun only when the graphics card has finished the last one, so a slow card has fewer pictures, and each shows what is true when it is begun. A window that is covered or minimised is not drawn. The title begins when the window can show it, and where a picture comes late it waits, so nothing of it is lost. On a pause it goes on for the readings on the wires. On all other screens it draws only what the pointer or a key changes.
- **Less motion** is a setting. There is no title then, no move of 0.3 s, no dot on a wire, and the rider sits still. Numbers, lines and the change of screens stay, each in one picture. The ride then draws only a few pictures a second.
- Not used: pulsing in time with anything, rolling digits, blur.

## The tones of the steps

A rider in an effort looks at the front wheel and not at the screen, and hears that a step ends. Two tones say it, and "Step tones" in the settings switches them off.

- **A tick** at 3, 2 and 1 seconds before a step changes, and **the change**, a fifth higher, longer and a little louder. The end of the ride has the same four.
- **A step under 10 s** has only its change. Ticks would be most of it.
- **A pause is silent.** Whoever skips a step hears only the change: on a pause not at once, but when the ride goes on.
- **The sound** is dry and soft: a sine of 660 or 990 Hz with a fifth of its second harmonic, 50 or 120 ms long. It rises within 4 ms, fades at once and ends at nothing, so it never clicks. Its peaks are at −16 and −12 dB of full scale; how loud that is, the volume of the system says. It is made of numbers in `crates/gui/src/tones/sound.rs`, there are no sound files.
- **The beat is even.** Every tone comes 40 ms after its moment. That leaves room for a moment that is late, so ticks are exactly a second apart.
- **They do not need the window.** On a ride they come from the seconds of the engine and not from the pictures, so they are heard on time when the window is covered or minimised.
- **Without an output** there is silence, and no word about it on the screen.

`takeapull-gui --at 3500 --tones ride.wav` writes the tones of a ride into a file, to look at them and to measure them.

## What the system says

Five things have no screen to stand on, because the window is not there yet or no longer, or because an answer is needed before anything is lost. For these the app asks the system for its own alert, with one sentence:

| sentence | when | keys |
|---|---|---|
| "Take a Pull is already open." | a second one is started on the same folder, but not by a key of the app: then [the window that is there](#the-simulator) says it | "OK" |
| "Take a Pull cannot open a window here: …" with the reason | not even the processor can draw one, see "Without a graphics card", or a library is missing, and then the reason is the name of its package | "OK" |
| "Take a Pull cannot start: …" with the reason, or "Take a Pull had to close." | an error or a fault in the program, at the start or later | "OK" |
| "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it." | after closing, as soon as that is known and before the links are closed, only if the trainer did not answer or was lost under load, and neither the summary nor the first screen has said it already | "OK" |
| "This ride cannot be saved: …" with the reason | after closing, or at "Done", only if the ride is stored nowhere | "Try again", and "Close without the ride" or "Go on without the ride" |

If both of the last two are due, that about the trainer comes first: it may still brake.

Nothing else is said this way. No sound, an effort or a day that could not be written are a line in the trace, if there is one.

Each system shows its own alert, with the same sentences and the same keys, and Enter is always the first key:

- **macOS** has its alert.
- **Windows** has the task dialog. It comes in front of other windows, because it is about a ride that somebody has just closed.
- **Linux** has nothing that belongs to every desktop. The app asks zenity, or kdialog first where KDE is. Both can be put away without a key, and this counts as "Try again", so that no ride is lost by it. With kdialog this takes a third key, "Ask me again". Without either program the sentences are in the terminal, and "Done" stays on the summary of a ride that is stored nowhere.

While the window is still there, on Windows and Linux it goes on under the question. There is one question at a time. Whoever closes the window under it, or presses "Done" once more, has the same question in front again, and the window stays until it is answered. On Windows the question belongs to the window, which takes no clicks meanwhile. On Linux no program can lay its window over that of another, so the question goes and comes anew, and an app in full screen [is a window until there is an answer](#full-screen).

**Files are chosen** in the dialog of the system: the open panel of macOS, the open dialog of Windows, and on Linux that of zenity or kdialog, in the same order as for an alert. Without either the first screen says "There is no dialog for files here. Install zenity or kdialog for it". None of these dialogs stands on a ride.

**A fault in the program itself,** or in a driver or a library, is said in the same way and not only in the terminal. The trainer comes first there too: the ride ends before anything is said. Before there was a window the app first tries once more with the processor alone. However the app ends, one line in the terminal says who wanted that: somebody closed the window, pressed the key to quit, a signal came, another window has taken over. On the screen nobody needs it.

**Under X11** a window needs the package `libxkbcommon-x11-0`, which a fresh Ubuntu does not have. If it is missing and the computer has Wayland as well, the window opens there. If not, the alert names the package.

## Staying awake

- **From "Start" until the trainer has let go** the app keeps the computer awake and asks the system not to slow it down. macOS and Windows do that to a program whose window nobody sees, and then the seconds, the target for the trainer and the tones would come late.
- **The display** stays on as well, because nobody touches a key on a ride. After 10 minutes of a pause, or of waiting for the first pedal stroke, it may sleep, and with the next pedal stroke it is kept on again.
- **Outside a ride** the app asks for nothing. A window that is seen again shows at once what is true then.
- **In the terminal** `takeapull ride` does the same, and so does `takeapull check` until the trainer has let go. On the simulator neither does.
- **Who is asked** differs: macOS gets an activity, Windows a power request (`powercfg /requests` lists it), and Linux is asked over D-Bus, first its login service and the screen saver, and the portal of the desktop as well. A system that refuses never holds up a ride.

## Cost

Measured without a window at 1600×1000 and a scale of 2 on an M1 Pro. One picture takes the graphics card about 4.1 ms, of which the contour around the rider is 2.5 ms. What the ride takes of one processor core at 30 pictures a second:

| part | share of a core |
|---|---|
| the ride, its lines and the bones of the rider | 1.5 % |
| the rider | 6 % |
| Slint | 5.5 % |
| **together** | **13 %** |
| the same on a pause, when only the dots move | 7 % |
| the title, at 60 pictures a second | 11 %, for its few seconds |
| the first screen, the summary, the calendar, the progress and the settings, and the screen before the first ride while no sensor is there | nothing is drawn while nobody touches it |

- **Most of it is the price of a picture, not of what is in it.** An empty picture sent to the graphics card 30 times a second takes 3.4 % already. Between two pictures the processor slows down and forgets: the same work takes a third of the time when picture follows picture without a pause. Presenting the picture in a window comes on top: there the ride takes 17 % and a pause 11 %, in full screen as well. The first screen takes less than 0.5 % while nobody touches it.
- **What is kept.** The words beside the rider, the wires that stand still and the workout are four pictures that change about once a second. Only the rider, the wire to the arm, the end of the ridden line and the dots are drawn for every frame. This took a third of the instructions away, and no pixel changed by more than 2 of 255.
- **[Full screen](#full-screen) costs the graphics card a little and the processor nothing.** One picture of the ride takes the card 3.2 ms in the window that opens on the display of a 14-inch MacBook Pro (1334×834 at 2), 3.7 ms on all of it (1512×982 at 2), 4.5 ms at 3840×2160 and 6.7 ms at 5120×2880. The processor carries out as many instructions for a picture at each of these sizes up to 3840×2160, within 2 of 100.
- **The ceiling is 20 % of a core** for the ride screen in the real window. Measured there were 16 to 20 %, so nothing is left below it, and nothing new on that screen may add to it.
- **The start.** The first picture is there 0.24 to 0.28 s after the start, and 0.44 to 0.58 s after it at the first of ten starts in a row. The limit is half a second. A start right after the computer has been switched on is not measured. The app takes 130 to 210 MB of memory.

## Without a graphics card

A window is drawn with Metal, DirectX 12 or Vulkan. A virtual machine, a very old computer or one without a driver has none of them, or only one that is made of software and takes about a second for a picture. There the processor draws the window:

- **The screens are the same**, with the same type, lines and colours.
- **The rider sits still, and nothing else moves that need not**, whatever is set under "Motion": there is no title, and nothing runs along the wires. The rider is drawn once by whatever card there is, and without any there are only the numbers. While somebody drags the window by its corner the picture of the rider is stretched with it, and one new picture at a time is on its way: the last one fits.
- **Only what has changed is drawn**, so the numbers are on time. There are a few pictures a second, one for every pixel that the small line of the cadence goes to the left: between four and eight, more in a larger window. Measured on an M1 Pro in the rhythm of a ride, with other programs at work beside it:

  | pixels | half of the pictures | the slowest |
  |---|---|---|
  | 1920×1080 | 16 ms | 50 ms |
  | 2560×1440 | 24 ms | 25 ms |
  | 3200×2000, the window of the design at 2 | 31 ms | 45 ms |
  | 3840×2160 | 41 ms | 46 ms |

- **It fills the screen all the same.** Even the largest is drawn in a twentieth of a second. A computer five times slower would show a number a quarter of a second late, and the ride and its recording do not wait for a picture.
- **OpenGL** is not used, although some of these computers have it. The rider cannot be drawn with it, and Slint warns of flaws in its own part. The app does not even ask for it: on Windows that alone makes a hidden window that never answers, and the end of a session would not get as far as the trainer.

If a graphics card promises more than it can do and the window does not come, the app begins again by itself in this way. `--processor` asks for it on any computer, in a window and in a picture.

## What Slint constrains

- **Paths.** A path is worked out anew for every picture of the window. Lines that stay as they are for many pictures have to be kept as pictures (`cache-rendering-hint`). Such a picture is blurred when it is scaled, so the design is scaled by its unit and not by a transform. Every kept picture costs a draw of its own in every frame, so many small ones are as bad as none: `Kept` in `parts.slint` puts whole regions together.
- **Large type.** Above 92 pixels of the screen, letters are drawn as paths too, with the same consequence.
- **Outlines of text** lie on the edge of the letters, half outside. The app takes the edges of a hollow figure from the font file, draws them twice as thick and covers all that is outside of the figure with the ground, so its outer edge is that of the solid figure.
- **Dashes** have fixed lengths in the markup and cannot scale. The app makes them itself.
- **Clipping** at an upright or level line is cheap. Rounded clipping costs a layer.
- **Text** is placed by its box and not by its ink, and Slint does not say where the ink is. The app reads that from the font files itself. Slint also spaces some pairs of letters more closely than a drawing tool may ("Target" is 3 narrower), and that cannot be switched off.
- No switching of OpenType features, no alignment of baselines in layouts, no blur, no shaders in the markup, no partial redraw with a graphics card.
- Slint is GPL-3.0-only, so the shipped binary is GPLv3 only, although our own code stays GPL-3.0-or-later.
