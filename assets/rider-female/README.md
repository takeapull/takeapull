# Female rider

![The female rider from the front right](preview/front.jpg)

A road cyclist with helmet, jersey, shorts, socks and shoes, posed with the hands on the brake hoods.
More views: [from the side](preview/side.jpg), [from behind](preview/back.jpg), [face](preview/face.jpg).

| | |
|---|---|
| [`rider-female.blend`](rider-female.blend) | for editing: 62,076 vertices, 60,447 quads and 1,422 triangles |
| [`rider-female.glb`](rider-female.glb) | for programs: the same shape as 122,316 triangles, 85,447 vertices |
| objects | the mesh `Rider` and the skeleton `Rig` |
| materials | 45 plain ones, no textures; there is a UV map |
| bones | 68, at most four a vertex |
| shape keys | `Hood grip`, which is on, and `Open hand`; only in the `.blend` file |
| animation | `Ride`: one turn of the cranks in one second, 73 keys |

| part | triangles |
|---|---|
| skin, nails, shorts | 46,420 |
| jersey with zip | 23,756 |
| shoes and socks | 18,164 |
| helmet with straps | 16,484 |
| hair | 11,920 |
| eyes, brows, lashes, lips | 5,572 |
| all | 122,316 |

## Skeleton

Metres, with the origin at the middle of the bottom bracket. All bone names begin with `Man.` for both riders; the sides
end in `.L` and `.R`.

- Trunk: `Pelvis`, `Spine1`, `Spine2`, `Chest`, `Neck`, `Head`, and `Hair1` to `Hair4` for the ponytail.
- Arm: `Clavicle`, `UpperArm`, `Forearm`, `Hand`, and three bones for each of `Thumb`, `Index`, `Middle`, `Ring` and
  `Pinky`, numbered from the palm.
- Leg: `Thigh`, `Shin`, `Foot`, `Toe`.
- Helpers, twelve in all: `Groin`, `Hip`, `KneeBack`, `KneeCap`, `KneeSide` and `KneeTop` on each side keep the volume
  of hip and knee. A new motion has to move them too, or the creases collapse. The crate
  [`takeapull-figure`](../../crates/figure/) does so.

In the clip `Ride`:

| degrees, 0 is straight | least | most |
|---|---|---|
| knee | 28 | 112 |
| elbow | 27 | 32 |

She fits [the bike in this repository](../bike/) as it is: put both files into one scene, and hands, feet and seat meet
it. For all six poses, and for elbows and wrists that also bend further, use [the scene](../scene/). It has the same mesh
with more bones in the arms.

## How she was made

Her shape was generated with Meshy, then retopologised, cleaned and rigged by hand and by script in Blender. Face, hair,
helmet, jersey and shoes are modelled anew after the generated ones.

## Open

- A few faces of the shorts stay folded, in the crease of the right hip and between the thighs. They cannot be seen.
- She has no blink and no other expression.

Licence: [CC BY-SA 4.0](../LICENSE). How to give credit, also for the motion: [`assets/README.md`](../README.md#licence-and-credit).
