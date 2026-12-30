# Road bike on a direct-drive trainer

![The bike from the front right](preview/front.jpg)

A road bike of size 49 with disc brakes. The rear wheel is off, and the bike stands on a direct-drive trainer.
More views: [from behind](preview/back.jpg), [drivetrain](preview/drivetrain.jpg), [cockpit](preview/cockpit.jpg).

| | |
|---|---|
| [`bike.blend`](bike.blend) | for editing: 101,483 vertices, 97,872 quads and 3,642 triangles |
| [`bike.glb`](bike.glb) | for programs: the same shape as 199,386 triangles |
| objects | 140, each named after its part |
| materials | 15 plain ones, no textures |
| skeleton, animation | none |

## Measures

Metres, with the origin at the middle of the bottom bracket. The table is in millimetres, ahead and up from there.

| | ahead | up |
|---|---|---|
| rear axle | -405 | 70 |
| front axle | 572 | 70 |
| guide pulley | -426 | -4 |
| tension pulley | -412 | -78 |
| feet of the trainer | | -271 |

The cranks are 165 mm long and stand level, the right one ahead. The front wheel measures 681 mm across the tyre.
The riders in this repository are fitted to exactly this saddle, bar and crank length: another size needs new poses.

Every object has its origin at the bottom bracket. To turn a wheel or a pulley, turn it about its axle in the table.
In the [scenes](../scene/) this is done: wheels, cranks, pedals and chain have nodes and bones of their own there.

## How it was made

The bike was generated with Meshy, then retopologised and cleaned in Blender. Groupset, cockpit, saddle, pedals, chain,
cassette, flywheel and trainer are modelled anew.

## Open

- Small round parts such as screws and pins have 10 to 18 sides. It shows only from very close.
- The power lead of the trainer ends 2.2 m behind the bottom bracket. Leave it out when you fit a camera to the bike.
- The trainer is a generic one. It does not say which trainers the app works with.

Licence: [CC BY-SA 4.0](../LICENSE). How to give credit: [`assets/README.md`](../README.md#licence-and-credit).
