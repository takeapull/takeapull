# More on opening the app

[Open the app](open-the-app.md) has the steps. This page has what few people need.

[`takeapull check`](#takeapull-check-from-the-download) · [A new version on a Mac](#a-new-version-on-a-mac) · [Intel Macs](#intel-macs) · [The app in your menu](#the-app-in-your-menu) · [Where your rides are](#where-your-rides-are) · [More on the simulator](#more-on-the-simulator) · [What has not been tried](#what-has-not-been-tried)

## `takeapull check` from the download

[Test your trainer](test-your-trainer.md#in-a-terminal) has the lines to type. What that page leaves out:

- **macOS.** Terminal may ask whether it may open your downloads and use Bluetooth. It needs both. If you would rather leave the mark "downloaded" on the tool, skip the line with `xattr`: macOS then stops the tool, and you let it through with *Open Anyway*, as in [steps 2 to 4](open-the-app.md#macos).
- **Windows.** This is the address line into which you type `cmd`:

  <img src="media/open/windows-3.png" width="749" alt="The folder takeapull-windows in the Explorer, with cmd in the address line">

  Here Windows should not warn you: it asks about a downloaded program when you open it with a click, not when you type its name. Smart App Control blocks it here too. In PowerShell the line is `.\takeapull check`.

## A new version on a Mac

It goes the same way as the first, and macOS will ask for Bluetooth again. If it refuses without asking, open *Terminal*, type `tccutil reset BluetoothAlways io.github.takeapull.takeapull`, press Enter and start the app again.

## Intel Macs

It is the same file: the app has a half for Intel, and your Mac picks it by itself. [Apple offers macOS 14](https://support.apple.com/en-us/105113) for the MacBook Pro and MacBook Air of 2018 or later, the iMac of 2019 or later, the Mac mini of 2018, the iMac Pro, and the Mac Pro of 2019. Older ones do not get macOS 14, and the app does not open on them.

We have not tried the app on a real Intel Mac. Whether you have trouble or none, [tell us](https://github.com/takeapull/takeapull/issues/new?template=first-rider.yml): you may be the first.

## The app in your menu

On Linux, copy its parts to where your desktop looks for them:

```sh
mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps
cp takeapull takeapull-gui ~/.local/bin/
sed "s|^Exec=.*|Exec=$HOME/.local/bin/takeapull-gui|" io.github.takeapull.takeapull.desktop > ~/.local/share/applications/io.github.takeapull.takeapull.desktop
cp io.github.takeapull.takeapull.svg ~/.local/share/icons/hicolor/scalable/apps/
```

The line with `sed` writes the full path of the app into its entry. Without that some desktops leave the entry out, because they do not look into `~/.local/bin`.

## Where your rides are

Not in the folder of the download, so you can delete it or replace it with a newer version at any time. [building.md](building.md#updating-and-removing) has the places. They stay there: [what leaves your computer, and what does not](privacy.md).

## More on the simulator

If the app has no button **Try without a trainer**, because it already knows a trainer or has a ride of yours, close it and open [the simulator](open-the-app.md#no-trainer) from a terminal, with one more word.

**macOS**, in *Terminal*:

```sh
open "/Applications/Take a Pull.app" --args --simulator
```

**Windows**, in a terminal in the folder `takeapull-windows`, opened [as for the check](test-your-trainer.md#in-a-terminal):

```bat
"Take a Pull.exe" --simulator
```

In PowerShell the line is `& ".\Take a Pull.exe" --simulator`.

**Linux**, in the folder `takeapull-linux`:

```sh
./takeapull-gui --simulator
```

The simulator keeps its rides, its calendar and its settings in a folder of its own, and yours are not touched. You can delete that folder at any time:

| System | Folder of the simulator |
|---|---|
| macOS | `~/Library/Application Support/Take-a-Pull-Simulator` |
| Windows | `%APPDATA%\Take a Pull Simulator\data` |
| Linux | `~/.local/share/takeapullsimulator` |

The file of such a ride has *Simulated* in its name, as in `2026-12-25 Simulated Threshold 3x9 min.fit`, so that nobody takes it for a real one.

**An hour in a minute.** If you do not want to wait, the tool can ride an hour for you in about a minute. Afterwards the ride is in the calendar of the simulator. Type this where you typed `takeapull check`; on Windows, leave out the `./`:

```sh
./takeapull ride th-delta-60-3x9 --sim --ftp 200 --speed 60
```

## What has not been tried

| File | Tried so far |
|---|---|
| `takeapull-macos.zip` | on Apple silicon with macOS 26, with half an hour on a real trainer, a Cycplus T2. The half for Intel ran there under Rosetta, not on a real Intel Mac |
| `takeapull-windows.zip` | on Windows 11 x64 in a virtual machine: rides in the window, one with the simulator and one over Bluetooth with an emulated trainer |
| `takeapull-linux.tar.gz` | on Ubuntu 26.04 x64 in a virtual machine: rides in the window with an emulated trainer over a Bluetooth that was emulated too, and about fifty with the command-line tool over a real one |

These were files that GitHub had built, and each was opened by [the steps](open-the-app.md), on 29 and 30 December 2026. These are open:

- a real trainer on Windows or Linux;
- the download itself in Edge;
- the app on a real Intel Mac. Rosetta, which runs programs for Intel on Apple silicon, does not show how the graphics of an Intel Mac draw the rider, how fast that is, or whether Bluetooth finds the trainer there;
- the app on Windows 10, and on any computer with Windows or Linux that is not a virtual machine;
- the simulator from a terminal. The line for macOS was tried with an app that was built on the same Mac, those for Windows and Linux not at all;
- the check of the origin. GitHub writes the proof for it only with a release from a public repository, and we have not followed the steps with such a file yet.

If a step is different for you, [tell us](https://github.com/takeapull/takeapull/issues/new?template=first-rider.yml): your system, its version and what it said.
