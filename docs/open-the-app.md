# Open the app

Your system warns you because it does not know who made this app, and it is right to. Telling it takes a certificate, which costs money, and we have none yet. Do not wave such a warning away for any other program. For this one, [check the file](#is-it-the-right-file).

[macOS](#macos) · [Windows](#windows) · [Linux](#linux) · [No trainer?](#no-trainer) · [Test your trainer](test-your-trainer.md)

## macOS

For macOS 14.2 or later, on Apple silicon. The same file has a version for Intel, which [nobody has tried on a real Intel Mac yet](more-on-opening.md#intel-macs).

1. Open `takeapull-macos.zip`, unless Safari has unpacked it already, and drag **Take a Pull** from its folder into your applications.
2. Open it. macOS says it could not verify the app. Press **Done**. The blue button throws the app away; it says *Move to Trash* or *Move to Bin*, depending on the English of your Mac.

   <img src="media/open/macos-1.png" width="372" alt="A question with the title Take a Pull.app Not Opened. At the left the button Done, at the right, in blue, Move to Bin">
3. In **System Settings**, **Privacy & Security**, scroll down to *Security* and press **Open Anyway**. The button stays for about an hour: if it is gone, repeat step 2.

   <img src="media/open/macos-2.png" width="470" alt="The part Security of the settings: Take a Pull.app was blocked to protect your Mac, and beside it the button Open Anyway">
4. macOS asks once more. Press **Open Anyway** again, and not the blue button, which deletes the app. Then it wants your password or your finger. After that a double click is enough.

   <img src="media/open/macos-3.png" width="372" alt="A question with the title Open Take a Pull.app? Three buttons, one under the other: in blue Move to Bin, then Open Anyway, then Done">
5. Asked about Bluetooth, press **Allow**: without it the app cannot find your trainer.

   <img src="media/open/macos-4.png" width="372" alt="Take a Pull.app would like to use Bluetooth. Take a Pull connects to your trainer and your heart rate strap. Two buttons: Don't Allow and Allow">

These steps were followed on Apple silicon with macOS 26, with a file from GitHub.

## Windows

For Windows 10 and 11, x64.

1. Your browser may hold the file back, because few people have downloaded it. Choose **Keep**: in Edge, in the menu beside the file.
2. Right-click `takeapull-windows.zip` in your downloads and choose **Properties**. At the bottom, tick **Unblock** and press **OK**. That tells Windows that you trust this one file.

   <img src="media/open/windows-1.png" width="389" alt="The lower end of the properties: Security, This file came from another computer and might be blocked to help protect this computer, with a tick at Unblock">
3. Right-click it once more and choose **Extract All**.
4. Open **Take a Pull** in the folder `takeapull-windows`.

Steps 2 to 4 were followed on Windows 11, in a virtual machine, with a file from GitHub. The app was ridden there with an emulated trainer, never with a real one: you may be the first.

**"Windows protected your PC"?** Then the tick was missing. **More info** and then **Run anyway** opens the app all the same, but Windows asks again every time. Better delete the folder and begin again with step 2.

<img src="media/open/windows-2.png" width="717" alt="Two blue windows with the title Windows protected your PC. The first has the link More info, the second the button Run anyway">

**No *Run anyway*?** Then Smart App Control is on, in *Windows Security* under *App & browser control*. It allows no exception for a single program, blocks even what you build yourself, and can only be switched off as a whole. We do not ask you to do that: this app will have to wait for you until it is signed.

## Linux

For Linux on x64 with glibc 2.35 or later: Ubuntu 22.04, Debian 12 and newer.

```sh
cd ~/Downloads
tar xzf takeapull-linux.tar.gz
cd takeapull-linux
./takeapull-gui
```

Linux does not warn you. But a fresh system may lack things that the app needs. This installs them all on Ubuntu and Debian:

```sh
sudo apt install bluez libdbus-1-3 libfontconfig1 libxkbcommon-x11-0 mesa-vulkan-drivers pipewire-alsa
```

On Ubuntu 22.04, write `libasound2-plugins` instead of `pipewire-alsa`. To have the app in your menu: [four more lines](more-on-opening.md#the-app-in-your-menu).

These steps were followed on Ubuntu 26.04, in a virtual machine, with a file from GitHub. The app was ridden there with an emulated trainer, never with a real one: you may be the first.

## Full screen

The app opens in full screen; the cross at the top right quits it. F11, on a Mac Ctrl+Cmd+F, or *Full screen* in the settings makes it a window, and it stays as you left it.

## No trainer?

Open the app and press **Try without a trainer**, under *Turn the pedals*. The app opens again with a simulated trainer: a rider who is not there pedals for you, holds what the workout asks for, and stops at the end. Every number is made up, Bluetooth is not used, and every screen says *Simulated*. Between rides, **Use my trainer** takes you back.

The button is not there if the app already knows a trainer or has a ride of yours. Then [a line in a terminal](more-on-opening.md#more-on-the-simulator) opens the simulator.

What you ride there is kept apart from your own rides, in [a folder of its own](more-on-opening.md#more-on-the-simulator). Its files have *Simulated* in their names and are [marked inside as well](fit.md#rides-that-nobody-rode).

## Is it the right file?

**Has it arrived whole?** Download `SHA256SUMS` from the same [release](https://github.com/takeapull/takeapull/releases/latest) into the same folder. Then, in a terminal:

**macOS**

```sh
cd ~/Downloads && shasum -a 256 --ignore-missing -c SHA256SUMS
```

**Windows**, in PowerShell

```powershell
cd ~\Downloads; Get-FileHash takeapull-windows.zip; Get-Content SHA256SUMS
```

**Linux**

```sh
cd ~/Downloads && sha256sum --ignore-missing -c SHA256SUMS
```

On macOS you want to see `takeapull-macos.zip: OK`, on Linux `takeapull-linux.tar.gz: OK`, and on Windows the same long number twice, in capitals the first time.

If Safari has unpacked the file, the `.zip` is in the Trash. Drag it back into your downloads first.

**Was it really built from the public source?** The numbers above cannot tell you that, because whoever could change the file could change them too. But GitHub writes down which file its machines have built from which source, and we cannot alter that. To ask, you need a GitHub account and GitHub's program [`gh`](https://cli.github.com). After `gh auth login`:

```sh
gh attestation verify takeapull-macos.zip --repo takeapull/takeapull
```

It names the source and the workflow, or it says that it knows no such file. It does not say that the source is good. You can [read it](https://github.com/takeapull/takeapull), and you can [build the app yourself](building.md).

[More on opening the app](more-on-opening.md): the warnings around `takeapull check`, a new version on a Mac, Intel Macs, where your rides are, and all that has not been tried.
