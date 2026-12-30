# Motion research

How people really move on a bike, reduced to numbers that a program can use. The riders of the ride screen are built on
it: the curves here are the pattern for their pelvis, trunk, head and legs, and for how much one turn of the cranks
differs from the next. [`docs/figure.md`](../docs/figure.md) says what was made of them.

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="pedalling/curves-phone.svg">
    <img src="pedalling/curves.svg" alt="Twelve small charts of one turn of the cranks: knee, hip, ankle, sole, pelvis, trunk, upper back and head, each in four positions. In the saddle the pelvis and the upper back move little. Out of it they swing several times as far.">
  </picture>
</p>

White is the comfortable position: the pelvis slides 8 mm to each side. Green is out of the saddle: it slides 35 mm, and
the upper back turns five times as far.

| folder | what it is |
|---|---|
| [`pedalling/`](pedalling/) | mean curves of 44 body measures over one turn of the cranks, for 42 combinations of position and cadence, from open motion capture |

Only group figures are published here: no recordings, no values of a single rider.

## Licence and credit

Everything in this folder is licensed under [Creative Commons Attribution 4.0 International](LICENSE) (CC BY 4.0). It is
derived from the work of others, who have to be named when you use it:

> Derived from "Dataset of Motion Capture of Cyclists" by Panayiotis Kyriakou, Yiorgos Chrysanthou and Marios Kyriakou
> (2024), Zenodo, <https://doi.org/10.5281/zenodo.10668611>, CC BY 4.0. Changed by Nikita Chuguevskiy for
> Take a Pull, https://github.com/takeapull/takeapull: turns of the cranks were cut out, resampled against the angle of
> the crank and averaged over riders.
