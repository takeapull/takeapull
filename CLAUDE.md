# CLAUDE.md

Guidance for agents working in this repository.

## What this is

Take a Pull: an open-source, local-first structured training app for smart trainers, plus Watt Commons, a public CC0 dataset donated by its riders, plus open models trained on that dataset.

The loop: pool data → train models → build the product. End goal: a good, open, free training product. No paid tier, ever.

Names: **Take a Pull** is the app and the project. **Watt Commons** is the dataset. The programs are `takeapull` and `takeapull-gui`.

Stage: pre-alpha. Player first. The dataset schema is designed alongside the player, not after it.

## Hard rules

- Local-first. No account, no cloud dependency. The app must work offline.
- No telemetry, no analytics, no crash upload. The app makes one network call by itself, and only after the rider has said yes to it: a quiet look for a new version in the releases on GitHub. It carries nothing about the rider, the device or the rides, never happens during a ride, can be switched off, and the README and the settings say so plainly. Every other call happens only when the user triggers it (donation, optional uploads).
- Donation is opt-in and previewable: the user sees the exact payload before sending. Names, addresses, position, serial numbers and the real date are taken out on the device. Never call the result anonymous: a random number and coarse facts go along, and a published copy cannot be recalled.
- Never record for donation: names, emails, account IDs, GPS position, device serials, MAC addresses, BLE device names, free text, exact birth date.
- Every field the recorder captures maps to `docs/dataset.md`. Adding or changing a recorded field means updating that doc in the same branch.
- Do not claim support for a trainer or sensor that was not tested on real hardware. Say "simulator only" when that is the case.
- Do not ship third-party workout libraries (TrainerRoad, Zwift and the like). Importing a user's own files is fine.
- Nothing from Garmin's FIT SDK, and no library that ships its table, goes into the app. See `docs/fit.md`.
- Name GoldenCheetah, TrainerRoad and other projects only factually. No affiliation claims.

## Stack

- Rust, stable toolchain, Cargo workspace.
- GUI: Slint. BLE: btleplug. Async runtime: tokio.
- The look follows `docs/design.md`: one accent, warm colours for heart rate only, motion only where that doc allows it. Changing a colour token, the typeface or a motion rule means updating that doc in the same branch.
- No terminal UI. The command-line tool is permanent: it is the hardware test bench and what tests and agents can drive without a screen.
- Core crates are UI-agnostic. No Slint types outside `gui`, no terminal handling outside `cli`.
- The engine takes commands and emits state snapshots and events. `cli` and `gui` are thin clients of it and hold no workout logic.
- A simulated trainer exists so the engine and UI are testable without hardware.
- Metric names in code and in the schema are neutral: weighted power, intensity, load. Do not use NP, IF or TSS as identifiers or field names.

Crates. Their names are the commit scopes. `commons` is still empty of features: it comes with wave 4.

| crate | job |
|---|---|
| `core` | domain model: workouts, sessions, zones, metrics |
| `ble` | BLE transport; FTMS, Cycling Power, Heart Rate, CSC |
| `engine` | workout execution: ERG control loop, recording, events. No device or UI dependencies |
| `ride` | one ride from plan to end: opens real or simulated devices, runs the engine. What `cli` and `gui` both call |
| `formats` | `.zwo` / `.erg` / `.mrc` import, FIT export; FIT import comes with wave 4 |
| `store` | local storage |
| `commons` | Watt Commons schema, what is taken out on the device, donation bundle |
| `sim` | simulated trainer and sensors |
| `figure` | the moving rider: where every bone is, for a pose, a moment of a ride or a change of pose. No UI types, no files read |
| `cli` | command-line tool: scan, GATT dump, ERG bench, headless ride |
| `gui` | desktop app |

Other scopes: `repo`, `docs`, `dataset`, `ci`.

The player is written from scratch. Do not copy code from other trainer apps: most are GPL or AGPL, and the library crates here are permissive.

## Licenses

| crates | license |
|---|---|
| `core`, `formats`, `commons` | `MIT OR Apache-2.0` |
| `ble`, `engine`, `ride`, `store`, `sim`, `figure`, `cli`, `gui` | `GPL-3.0-or-later` |

- A permissive crate never depends on a GPL crate. Dependencies point from the app towards the libraries only.
- Slint is used under its GPL option, which is GPL-3.0-only, so the shipped binary is GPLv3 only. Only `gui` may depend on it.
- Third-party dependencies of permissive crates must be MIT, Apache-2.0, BSD or similar. No GPL or AGPL there.
- Every crate sets `license` in its `Cargo.toml`.

## Hardware

First test target: Cycplus T2 direct-drive trainer, on macOS. It speaks FTMS with target power. What was measured on it is in `docs/hardware.md`; every new test on hardware goes there.

## Checks

Run before every commit:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI also runs `scripts/check-licenses.sh`: the dependency trees of the permissive crates may contain only permissive licenses. Run it locally when a dependency changes; it needs `cargo-deny` and `jq`.

## Git workflow

Work ships in waves. Small PRs do not go to `main`.

- `main` — releasable. It changes only through a wave PR. Agents never push to `main` and never merge into it; the maintainer merges.
- `wave/<n>-<slug>` — integration branch for one wave, cut from `main`. Example: `wave/1-first-ride`.
- `feat/<scope>-<slug>`, `fix/<scope>-<slug>`, `chore/<scope>-<slug>` — feature branches, cut from the current wave branch and merged back into it locally with `--no-ff`, without a PR. Push the wave branch after the merge.
- `spike/<scope>-<slug>` — throwaway experiments. Never merged and never pushed to the public repository. No public file points to one.
- Our own pull requests are for wave branch → `main` only. A contributor opens one against the branch named in the issue, see `CONTRIBUTING.md`. When the wave is done and checks pass on the wave branch: one PR. Merge commit, not squash, so feature commits survive.

## Commits

```
<type>(<scope>): <summary>

- <change>
- <change>
```

- Types: `feat`, `fix`, `chore`, `docs`, `refactor`, `test`, `perf`.
- Summary: imperative, lower case, no period, at most 72 characters.
- Body: dash bullets, one change each, a few words. No prose paragraphs.
- Caveman style: drop articles and filler, keep the technical fact.

Example:

```
fix(engine): improve telemetry stability

- debounce FTMS notifications
- drop power samples older than 2 s
- reconnect on GATT timeout
```

## Identity

Every commit carries the noreply address of GitHub, as author and as committer. Never set another one, and never pass `--no-verify` to a push.

## Pull requests

For our own, which are wave PRs. Same terse style. Title: `wave <n>: <slug>`. Body:

```
## What
- <one bullet per feature>

## Tested
- <what ran, on which hardware or simulator>

## Not done
- <known gaps>
```

## Writing

- Commits and PRs: terse, caveman style.
- `README.md` and `docs/`: plain, complete English for human readers.

## Where things are

- `README.md` — public pitch.
- `docs/README.md` — all pages, by who reads them. A new page goes in there.
- `docs/plan.md` — what works, what comes next, open questions.
- `docs/decisions.md` — what holds today, and why. A new decision goes there.
- `docs/hardware.md` — what was measured on real devices.
- `docs/dataset.md` — Watt Commons schema and privacy rules.
- `docs/privacy.md` — what stays on the disk, what goes out, what becomes public. A new network call or a new public name means updating it in the same branch.
- `docs/fit.md` — the FIT notice and the origin of its numbers.
- `docs/design.md` — the look: palette, typeface, logo, every screen, zones and motion. Its reference images are in `docs/design/`.
- `docs/figure.md` — how the riders move: poses, live model, changes between poses, limits, known misses.
- `assets/` — 3D models: riders, bike, and the scenes that the app loads. CC BY-SA 4.0.
- `research/` — measurements the motion of the riders rests on. CC BY 4.0.
