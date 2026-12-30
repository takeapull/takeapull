# Take a pull

In a paceline every rider takes a turn at the front. You need not write code for yours, and none of these takes an hour:

| You | Your pull | About |
|---|---|---|
| have a trainer | [run the check](docs/test-your-trainer.md) and send what it says | 10 min |
| have Windows or Linux | [open the app](docs/open-the-app.md), ride if you can, and [tell us what happened](https://github.com/takeapull/takeapull/issues/new?template=first-rider.yml) | 30 min |
| coach | [describe one workout](https://github.com/takeapull/takeapull/issues/new?template=workout.yml) in plain words | 30 min |
| design | look at the ride screen in the [README](README.md) from 1.5 m and [say which number you read last](https://github.com/takeapull/takeapull/discussions) | 10 min |
| work with data | read [what a ride would hold](docs/dataset.md) and [name the field you would miss](https://github.com/takeapull/takeapull/discussions) | 45 min |

A report that says "it did not work" is worth as much as one that says it did. Please leave out serial numbers.

**One person answers, twice a week.** Questions and doubts go to [Discussions](https://github.com/takeapull/takeapull/discussions). If you have heard nothing after a week, write again. A weak spot in security does not go there but [to us in private](SECURITY.md).

**Workouts are given under [CC0](https://creativecommons.org/publicdomain/zero/1.0/):** anybody may use, change and sell them without asking or naming you. So give only what is your own, and nothing from another app, a book or a plan.

## Code

1. **An issue first.** Say what you want to change and why, and wait for an answer. It would be a pity if you wrote something that does not fit [the plan](docs/plan.md). The answer also says which branch to start from, because `main` only gets finished work.
2. **With a test.** The simulated trainer in the app makes that possible without hardware. [docs/building.md](docs/building.md) gets you to a first build, and [docs/working-on-the-code.md](docs/working-on-the-code.md) from there to a first change. These three have to pass:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
3. **No support for a trainer or a sensor without a real test.** Code for a device that nobody has ridden may go in, but the app and the README then say "simulator only".
4. **Nothing from other training apps,** neither code nor workouts.
5. **Two things never go in:** a payment, and a connection to the internet that the rider has not asked for. The look for a new version is the only one that repeats by itself, and it begins only after the rider has said yes.

AI tools are welcome. The person who opens the pull request answers for it: they have understood every change, tried it, and may give it away.

## What you give, and what stays yours

By contributing you agree to this. There is nothing to sign: a tick in the pull request is enough.

- **Code** you give under [MIT No Attribution (MIT-0)](https://opensource.org/license/mit-0): anybody may use it for anything. The app that it becomes a part of stays free software under the GNU GPL.
- **Everything else,** such as models, pictures, sounds, texts and workouts, you give under [CC0](https://creativecommons.org/publicdomain/zero/1.0/). We publish it under the licence of the folder it goes to. If you changed something of ours, this is about your changes.
- **Your code stays yours.** You keep the copyright and may use the code elsewhere in any way you like.
- **For everything else you give up your rights,** as far as the law lets you: that is what CC0 means. You may go on using it, like everybody else.
- **It has to be yours to give:** made by you, and not owned by an employer or anybody else. If you are not sure, say so before you open the pull request.

**You are named** in the notes of the release that brings your work, by your name on GitHub, unless you would rather not be. The licences do not ask for that. We do it anyway.
