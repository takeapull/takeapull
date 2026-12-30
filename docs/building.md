# Build the app yourself

You need no knowledge of programming, but you will use a terminal: a window in which you type commands. Copy each line, press Enter and wait until it is done. If you only want to ride, [the download](open-the-app.md) is quicker.

[macOS](#macos-142-or-later) · [Windows](#windows-10-and-11) · [Ubuntu and Debian](#ubuntu-2404-or-later-debian-12-or-later) · [Fedora](#fedora) · [Arch](#arch) · [When something goes wrong](#when-something-goes-wrong) · [What has not been tried](#what-has-not-been-tried)

| | |
|---|---|
| Free disk space | about 5 GB on macOS and Linux, about 12 GB on Windows, most of it for tools that you can remove afterwards. The build itself took 2.2 GB on Ubuntu |
| Memory | 8 GB. One step of the build alone takes about 5 GB, so 4 GB may not be enough |
| Time | the build took 5 minutes on a MacBook Pro of 2021 with an M1 Pro, and 11 minutes on Windows with four virtual cores of such a Mac; an older laptop needs several times as long |
| Download | about 100 MB for the app and its parts, plus the tools |
| To run it | Bluetooth 4.0 or later, and a graphics card with Metal, Vulkan or DirectX 12. Without such a card the rider sits still |

**No trainer at hand?** The app has a simulated one, and you can look at everything with it. How to start it is said for each system.

Every way below gives you two programs: the app, and `takeapull`, the tool for the terminal with [`takeapull check`](test-your-trainer.md).

## macOS (14.2 or later)

1. Open **Terminal**: press Cmd-Space, type `Terminal` and press Enter. Install Apple's command line tools and confirm in the window that opens:

   ```sh
   xcode-select --install
   ```
2. Install Rust, the language that the app is written in. Press Enter when it asks:

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

   Close Terminal and open it again.
3. Fetch the source and build the app:

   ```sh
   git clone --depth 1 https://github.com/takeapull/takeapull
   cd takeapull
   sh scripts/bundle-macos.sh
   ```
4. Move the app to your applications and open it:

   ```sh
   mv "target/Take a Pull.app" /Applications/
   open "/Applications/Take a Pull.app"
   ```

   macOS does not warn you, because the app was made on this Mac.
5. When macOS asks whether the app may use Bluetooth, press **Allow**. Without it the app cannot find your trainer.
6. For the tool in the terminal, still in the folder `takeapull`:

   ```sh
   cargo install --locked --path crates/cli
   takeapull check
   ```

With the simulated trainer: `open "/Applications/Take a Pull.app" --args --simulator`.

After you have built a newer version, macOS may ask for Bluetooth again, or refuse without asking. If it refuses, type `tccutil reset BluetoothAlways io.github.takeapull.takeapull` and start the app again.

## Windows 10 and 11

1. Download `rustup-init.exe` from <https://rustup.rs> and start it. If Microsoft's build tools are missing, it offers to install them. Accept: this is the large download. If you would rather install them yourself, take the *Build Tools for Visual Studio* with the tools for C++ and the Windows SDK. The app needs both.
2. Open **PowerShell** from the start menu and install Git:

   ```powershell
   winget install --id Git.Git --source winget
   ```
3. Close PowerShell, open it again, and build:

   ```powershell
   cargo install --locked --git https://github.com/takeapull/takeapull takeapull-gui takeapull-cli
   ```
4. Start the app, or the check:

   ```powershell
   takeapull-gui
   takeapull check
   ```

With the simulated trainer: `takeapull-gui --simulator`. The programs lie in `%USERPROFILE%\.cargo\bin`. Right-click `takeapull-gui` there to pin it to the start menu.

## Ubuntu 24.04 or later, Debian 12 or later

```sh
sudo apt update
sudo apt install build-essential pkg-config git curl libasound2-dev libdbus-1-dev libfontconfig1-dev \
  libxkbcommon-x11-0 mesa-vulkan-drivers pipewire-alsa bluez
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
cargo install --locked --git https://github.com/takeapull/takeapull takeapull-gui takeapull-cli
takeapull-gui
```

Press Enter when the second and the third line ask. Of the second line, `libxkbcommon-x11-0` is needed to run the app under X11, and a fresh Ubuntu does not have it. The check is `takeapull check`, and with the simulated trainer it is `takeapull-gui --simulator`.

Do not use the package `rustc` of your distribution: it is usually older than the app needs, which is Rust 1.96.

## Fedora

```sh
sudo dnf install gcc pkgconf-pkg-config git curl alsa-lib-devel dbus-devel fontconfig-devel \
  libxkbcommon-x11 mesa-vulkan-drivers vulkan-loader pipewire-alsa bluez
```

Answer `y` when it asks: Enter alone means no here. Then go on with the line that begins with `curl` in the section for Ubuntu.

## Arch

```sh
sudo pacman -S --needed base-devel git rustup alsa-lib dbus fontconfig \
  libxkbcommon-x11 vulkan-icd-loader pipewire-alsa bluez
sudo systemctl enable --now bluetooth
rustup default stable
cargo install --locked --git https://github.com/takeapull/takeapull takeapull-gui takeapull-cli
~/.cargo/bin/takeapull-gui
```

Add the Vulkan driver of your graphics card: `vulkan-intel`, `vulkan-radeon` or `nvidia-utils`.

## When something goes wrong

| What you see | What it means | What to do |
|---|---|---|
| `cargo: command not found` | the terminal was open before Rust was installed | close it and open it again |
| `linker 'link.exe' not found`, or `the Windows SDK has a resource compiler` | Microsoft's build tools or the Windows SDK are missing | run `rustup-init.exe` again and accept the tools |
| `failed to find tool "clang"`, on Windows with an ARM processor | the part that makes the secure connection for the look for a new version needs `clang` there | add *C++ Clang tools for Windows* in the Visual Studio Installer, put the folder of `clang.exe` in your `PATH` and build again. Nobody has tried this yet |
| `linker 'cc' not found` | the C compiler is missing | install `build-essential`, `gcc` or `base-devel`, as above |
| `The system library 'alsa' ... was not found`, or `dbus-1`, or `fontconfig` | a development package is missing | repeat the install line of your system |
| `requires rustc 1.96 or newer` | Rust is too old | `rustup update` |
| `signal: 9, SIGKILL` | the computer ran out of memory | close other programs and add `-j 2` to the line with `cargo` |
| Windows: `An Application Control policy has blocked this file` | Smart App Control blocks unknown programs, also those you have built yourself | see [the page on opening the app](open-the-app.md#windows) |
| Linux: `Take a Pull cannot open a window here`, and the name of a package | a library is missing that knows your keyboard | install that package |
| The rider sits still | no usable graphics card or driver | Linux: install the Vulkan driver of your card, see above |
| Windows: flicker, or a crash at the start | a faulty Vulkan driver | in PowerShell, type `$env:WGPU_BACKEND="dx12"`, then `takeapull-gui` |
| Linux: no sound | the bridge to ALSA is missing | install `pipewire-alsa` |
| The trainer is not found | another app or a watch holds it | close other training apps, also on your phone, and pedal to wake the trainer |

## Updating and removing

On Windows and Linux, type the line with `cargo install` again. On macOS, type `git pull` in the folder `takeapull`, then go on with the script in step 3.

To remove the programs, type `cargo uninstall takeapull-gui takeapull-cli`. On macOS, type `cargo uninstall takeapull-cli` and move the app from your applications to the Trash.

Your rides stay in their own folder until you delete it:

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/Take-a-Pull` |
| Windows | `%APPDATA%\Take a Pull\data` |
| Linux | `~/.local/share/takeapull` |

## What has not been tried

- **macOS:** the build with the script was run and timed on a Mac on which the tools were already there. Nobody has followed these steps on a clean Mac, or on one with Intel. An app for Intel that was built on Apple silicon ran under Rosetta, not on a real Intel Mac.
- **Windows:** the app was built with Rust and Microsoft's build tools on Windows 11, in a virtual machine with an ARM processor. Since the app looks for a new version, a build for ARM needs `clang` as well, and that has not been tried; the virtual machine builds without this look. An Intel or AMD processor does not need `clang`. Nobody has followed the steps above from a clean Windows, or on a computer with an Intel or AMD processor.
- **Ubuntu 24.04, Debian 12, Fedora and Arch:** GitHub follows the commands of this page word for word on a fresh system in a container, x64, whenever the page changes and once a month. Both programs are built there and say their version. A container has no screen and no Bluetooth, so nobody has seen the window or a trainer on a system that was set up this way.
- **Ubuntu 26.04:** the app was built, opened and ridden with an emulated trainer, in a virtual machine with an ARM processor.
- The disk space on Windows is a guess.

If a line does not work for you, [tell us](https://github.com/takeapull/takeapull/issues/new?template=first-rider.yml): your system, its version, the line and what it said.

If you want to change something in the app, go on with [Working on the code](working-on-the-code.md).
