# How the riders move

The ride screen of the app shows a rider on a bike who pedals at your cadence, works as hard as you do and changes
position when the workout asks for it. This page explains where that motion comes from, what it does and where its limits
are.

The motion is computed for every frame by the crate [`takeapull-figure`](../crates/figure/). It is not a recording and
not a set of clips. The models are in [`assets/`](../assets/), the measurements in [`research/`](../research/).

![Both riders in the six poses: hoods, drops, aero, climb, standing, recovery](../assets/scene/preview/poses.jpg)

Three layers build on each other:

1. A **pose** is a set of numbers. The **solver** turns them into the places of all bones, so that shoes stay on the
   pedals, hands on the bar and the hips on the saddle.
2. The **live model** varies these numbers, so that no turn of the cranks is like the one before.
3. A **change** takes the rider from one pose to another.

None of the layers keeps anything between two frames. The same rider, moment, cadence and effort always give the same
picture, so a ride can be paused, drawn at any frame rate and tested without a screen. A frame takes less than 10 µs on
one core of an Apple laptop.

There are two riders. The code calls them `her` and `him`; their files are `rider-female` and `rider-male`.

## Where the numbers come from

The size and the timing of the swings come from riders who were recorded with motion capture on an indoor trainer. The
source is the dataset under [Credit](#credit); [`research/pedalling`](../research/pedalling/) has the averaged curves.

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="../research/pedalling/curves-phone.svg">
    <img src="../research/pedalling/curves.svg" alt="Twelve small charts of one turn of the cranks: knee, hip, ankle, sole, pelvis, trunk, upper back and head, each in four positions. In the saddle the pelvis and the upper back move little. Out of it they swing several times as far.">
  </picture>
</p>

This is one turn of the cranks as those riders made it: out of the saddle (green) the pelvis and the upper back swing at
least four times as far as in the comfortable position (white). The [measurements](../research/README.md) have a page of
their own.

Both riders of the app swing as the measured ones did on average, in these positions:

| pose | hands | swings of the measured position |
|---|---|---|
| `hoods` | on the hoods | comfortable |
| `drops` | low in the drops | aggressive |
| `aero` | palms on the horns of the hoods, forearms level | aero |
| `standing` | on the hoods, out of the saddle | standing |
| `climb` | at the lower end of the drops, out of the saddle | standing, 1.3 times as far to the side |
| `recovery` | on the tops, upright | straight arms, 0.8 times |

`climb` and `recovery` were not measured. They are built from the nearest position that was.

What the poses look like over one turn, in degrees, her / him. The lean is the line from hips to shoulders above level;
a straight knee or elbow is 0:

| pose | lean | knee, least to most | elbow |
|---|---|---|---|
| `hoods` | 34 / 30 | 29–112 / 38–114 | 30 / 28 |
| `drops` | 27 / 23 | 34–114 / 40–115 | 26 / 26 |
| `aero` | 26 / 23 | 33–114 / 40–115 | 66 / 66 |
| `standing` | 35–39 / 30–34 | 21–108 / 34–111 | 34–42 / 34–42 |
| `climb` | 25–30 / 20–25 | 21–108 / 34–110 | 16–25 / 16–25 |
| `recovery` | 41 / 38 | 23–111 / 35–113 | 15 / 15 |

The riders sit 7 to 15 degrees lower than the measured ones in every seated pose, because this bike has a lower bar for
the height of the hips.

## The solver

A pose says how the trunk moves over a turn of the cranks, how the foot tips, where knees and elbows point and what the
hands hold. For one moment the solver then does this:

1. **Trunk.** The pelvis goes to its place on the saddle or above it, and spine, neck and head follow. If a knee would
   open too far, the pelvis comes down by what is missing. Out of the saddle the leg that is down carries the hips.
2. **Legs.** The pedal gives the ankle, and the knee lies where thigh and shin meet.
3. **Hands and arms.** The grip gives the hand, and the elbow lies where upper arm and forearm meet. When the trunk
   sways the shoulder blades slide on the ribs by up to 35 mm, so the elbows stay calm, as those of the measured riders
   do.
4. **Helper bones.** They keep the skin in shape, see below.
5. **Hair and breath.** The end of her ponytail lies on her back and slides there when the head moves. The ribs and the
   belly grow and shrink.

Shoes and hands are exact by construction: over ten minutes of any pose the wrist is where its grip says to within the
last digits of the arithmetic.

### Helper bones

The skin of the riders was made for the hoods. In other poses plain bones would crease the shoulder, wring the forearm
like a towel and fold the elbow like a hose. So each arm has 25 bones more, there is one for the collar, and she has two
for her ponytail. They do nothing until a joint leaves the range for which the skin was made.

- **Shoulder**: eighteen bones between the collar bone and the upper arm, each with a part of the swing of the arm. Some
  of them sink when the arm comes down, so that the shoulder slopes.
- **Forearm**: two bones with half and all of the roll of the hand.
- **Elbow**: five bones that turn the skin round the joint into two shells which meet at a hinge under the point of the
  elbow. The elbows hold their shape up to a bend of 100 degrees. Beyond that his forearm runs into his sleeve.

What bones cannot do, the skin of a hand pressed against the bar and the shade that body and bike throw on each other, is
stored in the scene files. [`assets/scene`](../assets/scene/README.md#the-pose-table) describes that table.

## The live rider

A loop of one turn looks like a machine. The live model adds what a person adds. Everything comes from one noise
function with a seed: another seed is another rider, the same seed is always the same ride. The inputs are the time, the
turns of the cranks, the breaths, the cadence and the effort, which is power over threshold power.

**Swings.** Eleven movements of pelvis, chest, lean and head vary in size and timing from turn to turn, and their level
wanders, a little within a second and more over several. How much was measured, with exceptions listed under [Known
misses](#known-misses). Half of the variation is shared by the whole body, because a rider who pushes for some turns
pushes with everything.

**Cadence.** The size of a swing follows the cadence as measured. At 60 turns a minute the hips go 28 per cent further
from side to side than at 90. The range is 60 to 110; `drops` and `aero` take 75 to 110, `standing` and `climb` 60 to
90. Outside its range a pose moves as at the end of it.

In the app the rider does not stay in the saddle while the cranks go slowly. Below 50 turns a minute for more than 1 s `hoods`,
`aero` and `recovery` become `standing` and `drops` becomes `climb`, whatever the workout asks. From 58 for 3 s the rider
sits down again. The first 10 s after the legs have begun do not count, because a trainer smooths its cadence, nor does
a time without power. `standing` and `climb` then turn more slowly than any measured rider did, with the swings of 60.

**Effort.** From easy (0.55) to hard (1.05) the swings grow from 0.8 to 1.2 of their size, the trunk comes down by up to
2.4 degrees and the head by up to 8, and the small movements become rarer. `recovery` is made for an easy effort.

**Breath.** 18 breaths a minute when easy, 31 when steady and 44 when hard, each a little different from the last. Ribs
and belly grow, the back lifts and the shoulders rise. The breath is not tied to the pedals.

**Small movements**, at random moments:

| movement | what happens | in which poses |
|---|---|---|
| look | a glance down to the bar or to one side | all; rarer in `aero`, `standing`, `climb` and `recovery` |
| seat | the rider creeps 4 to 9 mm ahead on the saddle and pushes back | `hoods`, `drops`, `aero` |
| shoulders | one or both shoulders roll | all seated poses |
| elbow | one elbow gives for some seconds | all seated poses |
| sit up | the trunk comes up for 2 to 4 s and the chest opens | `recovery` |

On the hoods there is one about every seven seconds at an easy or steady effort and every twenty at a hard one.

## Changes between poses

A change is a plan, made once when a pose is called for, and a function of time that says where everything is on its
way. The plan fixes every start and every length. There are three kinds of steps:

| step | from and to | what happens |
|---|---|---|
| grip | seated to seated | the hands go one after the other, and the trunk goes with them |
| rise, sit | `hoods` and `standing`, `drops` and `climb` | the hips go over the nose of the saddle: up on a stroke of the pedal; on the way down first back, then down |
| strokes | `standing` and `climb` | each hand moves while the leg of its side comes up |

All other pairs are chains of these: out of the saddle a rider goes by the seated pose with the same grip, and to the
tops and away from them by the hoods.

- **One hand is always on the bar.** The second hand leaves 0.05 to 0.15 s after the first has arrived. Which hand leads
  is up to the seed; six riders of ten lead with the right.
- **A hand goes round the bar and not through it.** The ways are data, found by a search that kept the skin of the hand
  clear of bar, lever and hood. The fingers open nearly together and close one after the other, the forefinger first.
- **The trunk is down as long as a hand is.** Its way is split between the two hands so that neither arm comes out
  straight nor folds.
- **The legs never stop.** They follow the real cranks all the time.
- **Small movements fade** in the first 0.2 s of a change and come back after it.
- **Another call during a change** waits until the step under way is done, unless nothing has moved yet. Only the last
  call counts.

How long a change takes, in seconds, for her at a steady effort (his are within 0.1 s, but for `recovery` to `standing`,
where he takes 2.5):

| from, to | `hoods` | `drops` | `aero` | `standing` | `climb` | `recovery` |
|---|---|---|---|---|---|---|
| `hoods` | | 1.9 | 1.5 | 0.9 | 2.3 | 1.7 |
| `drops` | 1.8 | | 1.9 | 2.5 | 0.9 | 3.2 |
| `aero` | 1.7 | 1.9 | | 2.2 | 2.6 | 3.1 |
| `standing` | 1.3 | 2.9 | 2.4 | | 1.7 | 2.7 |
| `climb` | 2.9 | 1.3 | 3.0 | 1.7 | | 4.3 |
| `recovery` | 1.7 | 3.2 | 2.8 | 2.1 | 4.0 | |

These are the middle of 41 calls at one place of the turn. Steps out of the saddle wait for the right stroke, so a
single change can be half a turn longer or shorter. Over all cadences and efforts a change takes 0.6 to 5.1 s.

## Limits

`cargo test -p takeapull-figure --release -- --ignored` runs 3,360 rides: every pair of poses, both riders, four places
of the turn, three cadences and three efforts, and 1,200 rides with more calls on the way. The usual `cargo test` runs a
small part of them. The last column is the worst of all.

| what | limit | worst |
|---|---|---|
| bend of an elbow whose hand holds the bar, least | 11° | 11.0° |
| bend of an elbow whose hand moves, least | 8° | 11.6° |
| bend of an elbow, most | 78° | 77.1° |
| wrist to the thumb while the hand moves | 25° | 25.0° |
| wrist to the little finger while the hand moves | 20° | 20.0° |
| wrist back, and to the palm, while the hand moves | 60°, 40° | 57.1°, 9.8° |
| wrist to the little finger at any time | 40° | 37.5° |
| speed of a wrist | 1.6 m/s | 1.12 m/s |
| acceleration of a wrist | 3.5 g | 2.37 g |
| step of a joint of trunk and arms in 1/60 s | 27 mm | 24.0 mm |
| change of that step | 9.5 mm | 8.6 mm |
| times a hand gets quicker on its way | 1 | 1 |
| off the living rider before the call and 0.5 s after the end | 0 | below 10⁻⁹ m |

A living rider crosses some of these lines without any change, so a change is judged beside the riders who stay in the
poses it comes by. An elbow counts only when it is also beyond those riders at that moment, and a wrist on its way only
when it is also 1.5° beyond what one of the two grips would ask of it. Where the table shows the limit itself, such
moments are behind it. The living riders alone come down to 8° of bend in his `drops` and up to 79° in his `aero`, within
ten minutes.

The limits for the joints follow anatomy where it gives a number and are assumed otherwise. Those for speed come from how
fast a person reaches when at ease, about 1 m/s.

**What these tests do not see.** They work on the bones. How far the skin of a hand is in the bar, how close forearm and
knee come and how much saddle and body share were measured on the meshes when the motion was made. The tools for that
are not in this repository. Hands at rest were at most 0.8 mm deep in the bar.

## Assumed

These parts were not measured. They were chosen by anatomy and by eye:

- `climb` and `recovery`, as said above.
- How the turns are shared over spine, neck and head. The measurements know only pelvis, upper back and head.
- The head: it wanders less than that of the measured riders, 30 per cent of the quick part and 60 of the slow one. They
  looked about in a laboratory.
- Everything about breath, effort and the small movements.
- How feet, knees and elbows vary; only their spread was measured, and the riders stay below it.
- All times and lengths of the changes between poses, and that riders go to the tops by the hoods.

## Known misses

Compared with the measured riders, and with limits that were set for the live poses:

- **Her wrists in `standing`** bend up to 29° to the side of the thumb at an easy effort, where 25° was the limit. They
  are above it for 2 per cent of the time. An easy effort lifts the trunk, and the forearm stands steeper.
- **Her ponytail** comes off the back by more than wanted: in `standing` 13.7 mm further than in the plain loop, in
  `climb` 10.7 mm, where the limit was 10. It slides on a back that is taken as flat.
- **His seat in `drops`** goes 6.2 mm back, where the limit was 6.
- **The head turns too evenly.** In `hoods` and `recovery` the size of its turn varies by 0.6 to 0.7° from one turn of
  the cranks to the next, where 1.7° was measured.
- **The lean out of the saddle** swings by 2.3 to 2.5° for her, where 1.8° was measured.
- **His head in `aero`** sways by 26 mm to the side, where the measured riders had 18.
- **The size of some swings varies too little.** On the hoods the pelvis from side to side and its pitch, the roll of
  the chest and the lean have a quarter to three fifths of the measured spread. With more of it whole turns differed
  more than those of the riders did.
- **The timing of a swing does not follow the cadence.** The measured riders reach the side 43 degrees of the crank
  later at 110 turns a minute than at 60.

## Open

- The riders do not blink. They have no bones for the lids.
- The fingers do not move while a hand holds the bar.
- Her ponytail has no weight and no swing of its own.
- When the cadence changes in the middle of a change to or from `standing` or `climb`, a hand can come off the rhythm of
  the pedals for a moment. The plan was made for the cadence at the call.

## Credit

The size, timing and variation of the swings are derived from "Dataset of Motion Capture of Cyclists" by Panayiotis
Kyriakou, Yiorgos Chrysanthou and Marios Kyriakou (2024), Zenodo, <https://doi.org/10.5281/zenodo.10668611>, [CC BY
4.0](https://creativecommons.org/licenses/by/4.0/). The data was changed: curves over the angle of the crank were
averaged over several riders, reduced to sizes, peaks and spreads, and fitted to these two figures. No recording is in
this repository.
