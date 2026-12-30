# Rider, bike and trainer together

![Both riders in the six poses: hoods, drops, aero, climb, standing, recovery](preview/poses.jpg)

One file for each rider, with everything the ride screen needs. From left to right the picture shows `hoods`, `drops`,
`aero`, `climb`, `standing` and `recovery`. The [film](preview/ride.mp4) (18 s, no sound) shows both riders going from
`aero` to `hoods` and then out of the saddle.

| | [`female.glb`](female.glb) | [`male.glb`](male.glb) |
|---|---|---|
| triangles | 321,702 | 319,988 |
| vertices | 262,821 | 261,967 |
| nodes | 382 | 380 |
| materials, all plain colours | 60 | 59 |
| bones of the rider | 121 | 119 |
| bones of the chain | 112 | 112 |
| bytes | 17,033,220 | 16,944,316 |

Units are metres. X points ahead, Y up and Z to the rider's right; the origin is the middle of the bottom bracket.

**The six poses are not in the file as clips.** The only clip is `Ride`: one turn of the cranks on the hoods in one
second, 73 keys. Any glTF viewer can play it. For everything else the file holds what the bones alone cannot do, the
pose table below, and the crate [`takeapull-figure`](../../crates/figure/) computes the bones.
[`docs/figure.md`](../../docs/figure.md) explains the motion.

## Nodes

| node | what it does |
|---|---|
| `Rider` | the mesh of the rider, held by the skeleton `Rig` |
| `Rig` | the skeleton; its bones begin with `Man.` |
| `Chain`, `ChainRig` | the chain and its bones `Link000` to `Link111`, one a link |
| `Bottom bracket` | turns with the cranks; carries `Crankset`, `Spindle L` and `Spindle R` |
| `Spindle L`, `Spindle R` | 165 mm from the bottom bracket; each carries a pedal, which turns with the foot |
| `Axis Rotor (cassette + flywheel)` | turns with the chain |
| `Axis Guide pulley`, `Axis Tension pulley` | the two pulleys of the rear derailleur |

All other nodes are parts that stand still, named after what they are.

## Bones of the rider

The 68 bones of [the rider's own file](../rider-female/README.md#skeleton), with the same names, places and mesh. The
scene adds helpers, which share the skin of the arms anew:

| bones | what they are for |
|---|---|
| `Arm0`, `Arm25`, `Arm50`, `Arm75`, `Arm100` | the shoulder: steps between trunk and arm, each with so many per cent of the swing of the arm |
| `Blade25`, `Blade50`, `Blade75`, `Blade100` | the same steps for the skin that hangs on the collar bone |
| `ArmLow25` to `ArmLow100`, `BladeLow0` to `BladeLow75` | the same steps again, which sink when the arm comes down |
| `Swell` | the muscle behind the shoulder when the arm goes back |
| `Roll1`, `Roll2` | the forearm: half and all of the roll of the hand |
| `Tip`, `Tendon`, `Crook1`, `Crook2`, `Stay` | the elbow: its point, the tendon above it and the crook |
| `Nod` | the collar, when the neck bends back against the chest |
| `Tail1`, `Tail2` | her ponytail; he does not have them |

All but the last two rows are there for each side, `.L` and `.R`.

## The pose table

The mesh `Rider` is the pose `hoods`. What another pose changes in skin and light, beyond the bones, is stored in two
standard places of a glTF file, so other programs can open it and just do not use it.

**Skin of the hands and elbows: six sparse morph targets.** Their names are in `extras.targetNames` of the mesh, and
all their weights are 0.

| target | holds |
|---|---|
| `drops`, `aero`, `climb`, `recovery` | places and normals of the skin of the hands, laid against the bar at that grip |
| `open` | the same for a hand in the air |
| `elbows in aero` | normals at the points of the elbows, for the pose `aero`; no places |

`standing` has no target, because the hands hold the hoods as in `hoods`.

**Contact shade: vertex colours.** The shade that body, bike and clothes throw on each other, one byte a vertex for
each look; 255 is full light. Every mesh of the file has it.

| | red | green | blue | alpha |
|---|---|---|---|---|
| `COLOR_0` | `hoods` | `hoods` | `hoods` | 255 |
| `COLOR_1` | `drops` | `aero` | `standing` | `climb` |
| `COLOR_2` | `recovery` | `open` | 255 | 255 |

A viewer that knows nothing of this multiplies `COLOR_0` with the colours, as glTF says, and shows the hoods.

**Mixing.** Between two poses each look has a share, and the shares add up to 1. There are three sets of shares: one
for the trunk, one for the right and one for the left hand, because the hands move one after the other. A vertex takes
its shade from the three sets in the proportion in which it hangs on the bones of the right hand, of the left hand and
of the rest. The handlebar, `Cockpit left` and `Cockpit right`, goes with the hand on its side, everything else with the
trunk. In a pose one look has the share 1, and the picture is exactly that pose.

## Open

- The riders do not blink, and the fingers do not move on the bar.
- Rider and chain together have 233 bones for her and 231 for him, more than some engines take in one go.

Licence: [CC BY-SA 4.0](../LICENSE). How to give credit, also for the motion: [`assets/README.md`](../README.md#licence-and-credit).
