# Security

**Found a weak spot? Please tell us in private, not in an issue:** [write a report](https://github.com/takeapull/takeapull/security/advisories/new), which is the key *Report a vulnerability* in the tab *Security* of this repository. Only you and we can read it. You need a GitHub account for it; there is no other address.

Say what you did, with which version (`takeapull --version`) and on which system, and what happened. If it takes a file to show it, attach one that you made for this, and no ride of your own.

One person answers, twice a week, as with all other questions. If you have heard nothing after a week, write again in the same place. When it is repaired we say so in the notes of the release, with your name if you like. There is no money to give.

## What counts

- **Workout files** (`.zwo`, `.erg`, `.mrc`) from somebody else: whatever one can do beyond giving a wrong workout.
- **Bluetooth:** what a device nearby can do to the app by its name or by what it sends, and above all a way to keep a load on the trainer after the app should have let go.
- **The look for a new version:** the one call that the app makes by itself, and only after the rider has said yes. It may say nothing about the rider, and an answer may do nothing but name a version.
- **Rides and settings on the disk:** a way for them to get out of the computer without the rider, or to be damaged or lost through a file from elsewhere.
- **The report of `takeapull check`:** a name, an address or a serial number in it.
- **The downloads:** how they are built and published in `.github/workflows/`.

Only the latest release is repaired. A trainer that does not do what it should is no weak spot of this kind: that goes into [its form](https://github.com/takeapull/takeapull/issues/new?template=trainer-report.yml).
