# The numbers of the riders

Everything the crate knows about its two riders. `src/data.rs` builds these files into the program. The first key is the
rider in all files but `live.json`: `her` is `assets/rider-female`, `him` is `assets/rider-male`.
[`docs/figure.md`](../../../docs/figure.md) explains what the numbers do.

| file | what it holds |
|---|---|
| `body.json` | the body: where the joints are at rest and how the arms and the elbows work |
| `poses.json` | the six poses, and `accepted` |
| `grips.json` | wrists and fingers at each place on the bar |
| `live.json` | what makes a pose alive |
| `paths.json` | the ways of the hands from one place on the bar to another |

## Units and signs

Millimetres, degrees and seconds. X points ahead, Y to the rider's left, Z up; the origin is the middle of the bottom
bracket. Roll + has the right side down, pitch + tips ahead, yaw + brings the right side ahead. The crank is at 0 with
the right pedal ahead and at 90 with it down. A turn of four numbers is a quaternion, `w, x, y, z`.

A **wave** is `[mean, size, peak, size, peak]`: mean + size · cos(a − peak) + size · cos 2(a − peak), with `a` the angle
of the crank. One number alone stands still, three swing once a turn, five also twice.

## `poses.json`

The poses are `hoods`, `drops`, `aero`, `standing`, `climb` and `recovery`. The seventh, **`accepted`**, is the ride on
the hoods in which the riders were modelled and skinned. It is not a pose to ride in: the rules of the solver were made
so that it comes back unchanged, and everything they do to the skin is counted from it.

| key | what it is |
|---|---|
| `Pelvis` | waves of its place x, y, z and of its roll, pitch and yaw |
| `Spine1`, `Spine2`, `Chest`, `Neck`, `Head`, `Hair1` to `Hair4` | waves of roll, pitch and yaw, each against the bone below |
| `foot` | how far the toe points down |
| `knee` | how far the knee points outwards for 1 ahead |
| `elbow` | the direction in which the elbow points: ahead, outwards, up |
| `collar` | how far the shoulder goes up and ahead |
| `hands` | the name of a grip in `grips.json` |
| `bend` | the bend that the elbow keeps while the trunk moves |
| `swivel` | the elbow leaves its side by so many degrees about the line from shoulder to wrist |
| `twist` | what upper arm and forearm turn about themselves beyond the rule. Only her `accepted` has it |

Limbs of both sides share a wave, each at the angle of its own crank.

## `grips.json`

For each grip and side the place of the `wrist`, the `turn` of the hand and the `fingers`, each bone against the one
before. `hooks` is the lower end of the drops, for `climb`; `tops` is for `recovery`. `standing` holds the `hoods`.
`open` is the relaxed hand in the air. `says` tells the same grip in words of anatomy and is only there to be read.

## `body.json`

| key | what it is |
|---|---|
| `joint` | all joints at rest |
| `seat` | the point of the pelvis that the place of `Pelvis` means |
| `ankle` | the ankle over the middle of the pedal |
| `stretch` | the least bend of a knee |
| `sole` | the turn of the foot against the pedal at rest |
| `chest axes` | ahead, left and up, as the chest has them |
| `arm`, `arm turn`, `hinge`, `hinge easy`, `roll`, `neck turn` | how arms and neck lie in `accepted`, from which the helper bones count |
| `elbow` | the shape of the elbow when it bends further than in `accepted` |
| `tail`, `tail flat` | her ponytail and the plane of the back on which it lies |
| `plate` | points on sacrum, back and helmet, where the measured riders wore their markers. The crate does not read them |

## `live.json`

`poses` has for each pose and rider:

| key | what it is |
|---|---|
| `signal` | eleven movements of trunk and head: how large each swings, how much it varies from turn to turn, how its level wanders, how it follows the cadence, and which bones it moves |
| `seat`, `low` | which bones move when the seat goes 1 mm ahead, and when the trunk comes one degree lower |
| `elbows take` | the share of the wander of the lean that the elbows take; the saddle takes the rest |
| `kinds` | how much the pose has of each small movement |
| `stands` | out of the saddle: how the leg that is down carries the hips |
| `limbs` | how lively feet and knees are |
| `cadence`, `home`, `deep`, `low share` | only where a pose differs: its range of cadence, its usual effort, the depth of its breath, how far it follows the effort |
| `spreads` | a note of how the numbers were fitted. The crate does not read it |

The entries of a signal are described under `about` in the file. Everything outside `poses` is assumed and not measured,
except `cadence wander`: the clocks of the noise, effort, breath and the small movements.

## `paths.json`

A way for each pair of grips and each direction, told for the right hand; the left has it as in a mirror.

| key | what it is |
|---|---|
| `goes` | from when to when the wrist travels, as parts of the time of the way |
| `wrist`, `turn` | how far place and turn are off the straight way, at seven points along it |
| `lets go`, `takes hold` | when each finger opens and closes, and how long it takes |
| `fades` | how far from a grip the skin of the grip goes over into that of the open hand |
| `aside` | a detour, of which every change takes some, so that no two are alike |

## Credit

The swings in `poses.json` and the signals in `live.json` are derived from "Dataset of Motion Capture of Cyclists" by
Panayiotis Kyriakou, Yiorgos Chrysanthou and Marios Kyriakou (2024), Zenodo,
<https://doi.org/10.5281/zenodo.10668611>, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). They were changed:
curves over the angle of the crank were averaged over several riders, reduced to sizes, peaks and spreads, and fitted to
these two figures. No recording and no value of a single rider is included. The averaged curves are in
[`research/pedalling`](../../../research/pedalling/).
