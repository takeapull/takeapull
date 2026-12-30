# Reference curves of pedalling

How knee, ankle, hip, pelvis, trunk, head and elbow move over one turn of the cranks on an indoor trainer: the mean of
several riders, how much the riders differ, and how much a rider differs from one turn to the next.

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="curves-phone.svg">
    <img src="curves.svg" alt="Twelve small charts of one turn of the cranks: knee, hip, ankle, sole, pelvis, trunk, upper back and head, each in four positions. In the saddle the pelvis and the upper back move little. Out of it they swing several times as far.">
  </picture>
</p>

The picture shows twelve of the measures, on the road bike at 67.5 to 95 turns a minute. White is the comfortable
position with the standard deviation between riders as a band, green is standing. Grey dashes are the aggressive position,
which the picture calls drops because the hands are 91 mm lower, and grey dots are aero. Each seated position rests on six
riders and about 200 turns, standing on five riders and 106 turns; for the head it is one rider fewer. The lines end at
355 degrees, the last step of the file.

| file | what it is |
|---|---|
| [`curves.json`](curves.json) | all curves with units, definitions, spreads and notes on what to trust |
| [`curves.svg`](curves.svg) | twelve of them as a picture |
| [`curves-phone.svg`](curves-phone.svg) | the same picture for narrow screens |

The source is "Dataset of Motion Capture of Cyclists" by Panayiotis Kyriakou, Yiorgos Chrysanthou and Marios Kyriakou
(2024), Zenodo, <https://doi.org/10.5281/zenodo.10668611>, CC BY 4.0. The files here are changed from it: turns were cut
out, resampled against the angle of the crank and averaged. They hold no recordings and no values of a single rider.
The scripts that did this are not in the repository; the method is described below.

## Reading the file

- `crank_angle_grid_deg`: 72 steps of 5 degrees. 0 is the right pedal at the top, 90 the right pedal ahead.
- `conditions`: 42 of them, named after bike, position and cadence, such as `road_aero_90`. Each has `quantities`, and
  each quantity has
  - `mean`, the mean of the riders' own mean curves, every rider with the same weight,
  - `sd_between_riders`, the standard deviation of those curves,
  - `sd_between_turns`, how much a rider differs from turn to turn,
  - `summary`, the least and the greatest value and where they lie.
- `definitions`: what each of the 44 quantities means, its unit and its sign.
- `variability`: how size, timing and level of a movement wander from turn to turn.
- `skeleton_vs_markers`: how well the two sources of the dataset agree.

Quantities of a leg or an arm are given against the pedal of their own side, and both sides are pooled. For the left leg
of a figure read the curve half a turn on. Names that end in `_markers` come from the markers alone.

## Data

Nine riders were used, six on a road bike and three on a time trial bike. Two more could not be used, because parts of
their bodies were not captured. A curve on the road bike rests on four to six riders, on the time trial bike on two or
three.

For each rider the dataset has a computed skeleton (24 or 30 pictures a second) and the raw LED markers (60 a second).
Nearly all skeletons are one template that is not scaled to the rider, so lengths and absolute angles from them are
weak. The markers sit in small plates on shoes, shanks, thighs, sacrum, upper back and head.

## Method

1. **Crank.** The spindle of the pedal is the point fixed to the shoe that stays best on a circle. Its angle about the
   middle of that circle is the angle of the crank. For two riders without plates on the shoes the lower shank had to do;
   their phase may be off by about 10 degrees.
2. **Positions.** The recordings do not say which position is ridden. It was found by the order of cadences in the
   protocol (60, 75, 90, 100 and 110 turns a minute; out of the saddle 60, 75 and 90) and checked against the lean of the
   trunk and the height of hands and pelvis. "Standing" means the pelvis is at least 40 mm higher than when seated.
3. **Turns.** Each turn is resampled to 72 steps. A turn is dropped when the crank runs backwards, when a joint jumps, when
   the pedal leaves its circle, when left and right disagree, or when the curve is far from the rider's other turns.
4. **Means.** A rider counts in a condition with at least five turns. Curves are averaged per rider first and then over
   riders.

## Main results

Road bike, comfortable position, 67.5 to 95 turns a minute: six riders, 208 turns, 81 a minute on average.

| quantity | least, at crank angle | greatest, at crank angle |
|---|---|---|
| knee, 0 is straight | 30°, 165 | 104°, 345 |
| hip, between trunk and thigh | 60°, 10 | 109°, 175 |
| ankle, above 90 toe down | 86°, 45 | 105°, 175 |
| sole, toe down | 9°, 105 | 48°, 290 |
| pelvis to the side, rolling | -1.7°, 30 | 1.7°, 205 (right side down) |
| pelvis, turning | -3.2°, 30 | 3.1°, 180 (right side ahead) |
| pelvis to the side, sliding | -8.0 mm, 355 | 7.6 mm, 175 (to the right) |
| upper back, turning | -2.6°, 355 | 2.8°, 175 |
| head to the side | -14 mm, 215 | 15 mm, 45 |

The trunk leans 45 degrees above level and keeps that within half a degree. The elbow bends 29 degrees and hardly
changes. The nod of the head goes only half a degree each way with the pedals; its wandering from turn to turn is larger,
about 3 degrees.

**Aggressive and aero.** The trunk leans at 36 and 33 degrees, the pelvis is tipped 7 and 9 degrees further ahead, and the
hip closes by 7 and 10 degrees. In aero the head is 120 mm lower and the hands are 87 mm further ahead. The legs stay the
same, except for the ankle, whose toe points down about 3 degrees less. Pelvis and upper back sway more: by 33 to 51 per
cent in the aggressive position, by 7 to 18 per cent in aero.

**Standing.** The pelvis is 62 mm higher and 200 mm further ahead, nearly over the bottom bracket. The knee opens to 16
degrees and the hip to 128. The middle of the body moves several times as much as in the saddle: the pelvis rolls 8 and
turns 13 degrees to each side, slides 35 mm to each side and goes up and down twice a turn. It also keeps better
time: the peaks of these three movements wander by 7 to 10 degrees of crank angle, against 14 to 31 in the saddle. The
trainer stood still, so the bike did not lean.

**Cadence.** In the saddle the pelvis slides least at 90 turns a minute: 13 mm in all, against 22 at 60 and 19 at 110. The
head slides more the faster the legs go, 25 mm at 60 and 35 at 110.

## What to trust

| quantity | how much |
|---|---|
| sole against the road | high: the plate on the shoe moves with the pedal, and both sources agree within 3 to 7 degrees |
| pelvis: rolling, turning, sliding; upper back: turning, rolling (`_markers`) | high |
| head to the side and nod (`_markers`) | medium to high |
| knee | shape high, level medium: the skeleton lies 13 degrees below to 11 above the markers, leg by leg. Use `knee_flexion_markers` |
| ankle | medium for `ankle_angle_markers`; do not use the one of the skeleton |
| lean of the trunk, hip | medium: from the skeleton only |
| knee to the side | low to medium: the riders do not agree on its timing |

The sources contradict each other in three places. The skeleton lets the pelvis go up and down three times as far as the
markers do. Its shoulder line turns less and later than the plate on the upper back. Its head moves a third as far to the
side as the plate on the head, which sits on top and also shows the roll of the head.

## What the data cannot say

- How the speed of the crank changes within a turn: the riders differ in its phase. Use a constant speed.
- Absolute angles of head, elbow and side tilt of the pelvis. The riders differ by 18 to 21 degrees in head and elbow.
- Ankle and foot on the time trial bike. Those curves are left out of the file.
- Standing above 90 turns a minute, and drift over more than about a minute: neither was recorded.
- Proportions of a body, the sway of a bike on the road, and differences between left and right.

Licence: [CC BY 4.0](../LICENSE). The line of credit to use is in [`research/README.md`](../README.md#licence-and-credit).
