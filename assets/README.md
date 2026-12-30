# 3D models

The rider, the bike and the trainer of the ride screen, as files you can open, change and reuse.

![Both riders in the six poses](scene/preview/poses.jpg)

| folder | what it is | open it when you want to |
|---|---|---|
| [`bike/`](bike/) | road bike on a direct-drive trainer | change the bike or the trainer |
| [`rider-female/`](rider-female/) | female rider with skeleton and grips | change her body, clothes or weights |
| [`rider-male/`](rider-male/) | male rider with the same skeleton | change his |
| [`scene/`](scene/) | rider, bike and trainer together, one file per rider | show them in a program: these are the files for the app |

The motion is not in these files, apart from one turn of the cranks for a first look. It is computed by the crate
[`takeapull-figure`](../crates/figure/) and explained in [`docs/figure.md`](../docs/figure.md).

## Opening the files

- `.blend`: Blender 5.3 or later. Nothing is linked to other files, and no add-on is needed.
- `.glb`: any program that reads glTF 2.0. All materials are plain colours, so there are no texture files.

Units are metres. In the `.blend` files X points ahead, Y to the rider's left and Z up; in the `.glb` files X points
ahead, Y up and Z to the rider's right. The origin is the middle of the bottom bracket in every file, so rider and bike
fit together as they are.

## How they were made

The shapes were generated with Meshy. They were then retopologised, cleaned and rigged in Blender, by hand and by
script; the groupset, the cockpit, the saddle, the chain and most of the trainer were modelled anew. The riders are
nobody in particular, and the bike and the trainer are no real products: there are no logos and no brand names.

## Licence and credit

Everything in this folder is licensed under
[Creative Commons Attribution-ShareAlike 4.0 International](LICENSE) (CC BY-SA 4.0). You may use, change and sell it,
as long as you name the source and share your changes to the models under the same licence. A line such as this is
enough:

> 3D models by Nikita Chuguevskiy from Take a Pull, https://github.com/takeapull/takeapull, CC BY-SA 4.0

The turn of the cranks in the clips named `Ride` rests on measured motion: "Dataset of Motion Capture of Cyclists",
Kyriakou, Chrysanthou and Kyriakou, 2024, <https://doi.org/10.5281/zenodo.10668611>, CC BY 4.0. The recordings were
averaged over several riders and fitted to these figures. See [`research/`](../research/).
