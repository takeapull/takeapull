#!/bin/sh
# Packs the app, the command-line tool and the licence texts into the file that a release offers for this system.
# Usage: scripts/pack.sh macos|windows|linux. Each is made on its own system; the result is in target/pack.
# .github/workflows/release.yml calls it, and what a tester does with the files is in docs/open-the-app.md.
set -eu
cd "$(dirname "$0")/.."

system=${1:-}
name="Take a Pull"
work=target/pack
# On every system the tester ends up with this folder. Windows makes it by itself, from the name of the file.
folder="$work/takeapull-$system"
licenses="$folder/Licenses"
home=https://github.com/takeapull/takeapull
version=$(cargo pkgid --locked -p takeapull-gui | sed 's/.*[#@]//')
commit=$(git rev-parse HEAD)

case $system in
(macos | windows | linux) ;;
(*) echo "usage: scripts/pack.sh macos|windows|linux" >&2 && exit 2 ;;
esac
rm -rf "$work"
mkdir -p "$licenses"

case $system in
(macos)
    scripts/bundle-macos.sh --release
    cp -R "target/$name.app" "$folder/"
    cp target/takeapull "$folder/"
    scripts/crate-licenses.sh aarch64-apple-darwin >"$licenses/Crates.txt"
    ;;
(windows)
    # The runtime of C is built in: a fresh Windows may not have VCRUNTIME140.dll.
    target=x86_64-pc-windows-msvc
    RUSTFLAGS="-C target-feature=+crt-static" \
        cargo build --release --locked --target $target -p takeapull-gui -p takeapull-cli
    # Whoever clicks on a program should find the app: the two would differ by "-gui" only.
    cp target/$target/release/takeapull-gui.exe "$folder/$name.exe"
    cp target/$target/release/takeapull.exe "$folder/"
    if grep -aqi -e 'vcruntime140' -e 'msvcp140' "$folder/$name.exe" "$folder/takeapull.exe"; then
        echo "a program asks for the runtime of C, which a fresh Windows does not have" >&2
        exit 1
    fi
    # crate-licenses.sh cannot read the paths of Windows, so another system writes this file: see release.yml
    cp target/crates-windows.txt "$licenses/Crates.txt"
    ;;
(linux)
    cargo build --release --locked -p takeapull-gui -p takeapull-cli
    cp target/release/takeapull-gui target/release/takeapull "$folder/"
    # for the menu of the desktop
    cp crates/gui/linux/io.github.takeapull.takeapull.desktop crates/gui/linux/io.github.takeapull.takeapull.svg "$folder/"
    scripts/crate-licenses.sh x86_64-unknown-linux-gnu >"$licenses/Crates.txt"
    ;;
esac

cp LICENSE "$licenses/Take a Pull, GPL-3.0.txt"
cp NOTICE "$licenses/Notice.txt"
cp LICENSE-APACHE "$licenses/Libraries of Take a Pull, Apache-2.0.txt"
cp LICENSE-MIT "$licenses/Libraries of Take a Pull, MIT.txt"
cp crates/gui/fonts/OFL.txt "$licenses/Typeface, OFL-1.1.txt"
cp assets/LICENSE "$licenses/Rider, bike and trainer, CC-BY-SA-4.0.txt"
cp research/LICENSE "$licenses/Motion of the rider, CC-BY-4.0.txt"
# Whose work is in it: the words are those that macOS shows in the window "About Take a Pull", which has to be RTF.
sed -e '1d; $d; /^The licences are in the app/d' \
    -e 's/{\\field{[^"]*"\([^"]*\)"}}{\\fldrslt Slint}}/Slint, \1/; s/{\\field{[^"]*"\([^"]*\)"}}{[^}]*}}/\1/' \
    -e 's/^\\pard\\sa120 //; s/^{\\b \([^}]*\)}\\line /\1: /; s/\\par$//' \
    -e "s/\\\\'9[34]/\"/g; s/\\\\'a9/(c)/g" -e G \
    crates/gui/macos/Credits.rtf >"$licenses/Credits.txt"
if grep '[\\{}]' "$licenses/Credits.txt"; then
    echo "crates/gui/macos/Credits.rtf has something that this script cannot make plain" >&2
    exit 1
fi
cat >"$folder/Read me.txt" <<END
Take a Pull $version

How to open the app, how to run "takeapull check", and how to see whether this file is the right one:
$home/blob/$commit/docs/open-the-app.md

Built from this source, which is free software under the GNU GPL, version 3:
$home/tree/$commit

Whose work is in it, and under which licence: Credits.txt in the folder Licenses.
END
if [ "$system" = linux ]; then
    cat >>"$folder/Read me.txt" <<END

What it needs: Linux on x64 with glibc 2.35 or later, ALSA, D-Bus, Fontconfig, libxkbcommon, under X11 also libxkbcommon-x11,
BlueZ for Bluetooth, and a Vulkan driver, without which the rider sits still. On Ubuntu and Debian all of it comes with:

sudo apt install bluez libdbus-1-3 libfontconfig1 libxkbcommon-x11-0 mesa-vulkan-drivers pipewire-alsa

On Ubuntu 22.04, libasound2-plugins takes the place of pipewire-alsa.
END
fi

cd "$work"
case $system in
(macos) ditto -c -k --norsrc --noextattr --noqtn --keepParent takeapull-macos takeapull-macos.zip ;;
# the tar of Windows itself, which can make a zip; the one of Git cannot
(windows) cd takeapull-windows && /c/Windows/System32/tar.exe -a -c -f ../takeapull-windows.zip -- * ;;
(linux) tar -c -z --owner=0 --group=0 -f takeapull-linux.tar.gz takeapull-linux ;;
esac
