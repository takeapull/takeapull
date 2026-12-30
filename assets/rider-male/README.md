# Male rider

![The male rider from the front right](preview/front.jpg)

A road cyclist with helmet, jersey, shorts, socks and shoes, posed with the hands on the brake hoods.
More views: [from the side](preview/side.jpg), [from behind](preview/back.jpg), [face](preview/face.jpg).

| | |
|---|---|
| [`rider-male.blend`](rider-male.blend) | for editing: 61,753 vertices, 59,322 quads and 1,958 triangles |
| [`rider-male.glb`](rider-male.glb) | for programs: the same shape as 120,602 triangles, 84,529 vertices |
| objects | the mesh `Rider` and the skeleton `Rig` |
| materials | 44 plain ones, no textures; there is a UV map |
| bones | 68, at most four a vertex |
| shape keys | `Hood grip`, which is on, and `Open hand`; only in the `.blend` file |
| animation | `Ride`: one turn of the cranks in one second, 73 keys |

| part | triangles |
|---|---|
| skin, nails, shorts | 45,076 |
| jersey with zip | 22,996 |
| shoes and socks | 19,508 |
| helmet with straps | 16,196 |
| hair | 11,670 |
| eyes, brows, lashes, lips | 5,156 |
| all | 120,602 |

## Skeleton

Metres, with the origin at the middle of the bottom bracket. All bone names begin with `Man.` for both riders; the sides
end in `.L` and `.R`.

- Trunk: `Pelvis`, `Spine1`, `Spine2`, `Chest`, `Neck`, `Head`, and `Hair1` to `Hair4`, which hold nothing on
  him: his hair goes with the head.
- Arm: `Clavicle`, `UpperArm`, `Forearm`, `Hand`, and three bones for each of `Thumb`, `Index`, `Middle`, `Ring` and
  `Pinky`, numbered from the palm.
- Leg: `Thigh`, `Shin`, `Foot`, `Toe`.
- Helpers, twelve in all: `Groin`, `Hip`, `KneeBack`, `KneeCap`, `KneeSide` and `KneeTop` on each side keep the volume
  of hip and knee. A new motion has to move them too, or the creases collapse. The crate
  [`takeapull-figure`](../../crates/figure/) does so.

In the clip `Ride`:

| degrees, 0 is straight | least | most |
|---|---|---|
| knee | 37 | 114 |
| elbow | 26 | 30 |

He fits [the bike in this repository](../bike/) as it is: put both files into one scene, and hands, feet and seat meet
it. For all six poses, and for elbows and wrists that also bend further, use [the scene](../scene/). It has the same mesh
with more bones in the arms.

## How he was made

His shape was generated with Meshy; the clean mesh of the [female rider](../rider-female/) was then laid onto it and
rigged by hand and by script in Blender. Helmet and shoes are hers, fitted to him; face, hair and jersey are his own.

## Open

- At the top of the stroke a few faces fold in two creases, under the hem of the jersey and beside the nose of the
  saddle. They cannot be seen from outside.
- The saddle reaches a little deeper into his shorts than into hers.
- The collar stands a few millimetres off his neck, which shows as a thin shadow from very near.
- He has no blink and no other expression.

Licence: [CC BY-SA 4.0](../LICENSE). How to give credit, also for the motion: [`assets/README.md`](../README.md#licence-and-credit).
