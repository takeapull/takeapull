#!/bin/sh
# Builds the desktop app as target/Take a Pull.app, for the kind of Mac it runs on.
# Needs Rust and the command line tools of macOS (`xcode-select --install`), and nothing else.
# With --release it is made for every Mac, with the command-line tool beside it as target/takeapull. That needs both
# targets of Rust: rustup target add aarch64-apple-darwin x86_64-apple-darwin
set -eu
cd "$(dirname "$0")/.."

from=crates/gui/macos
app="target/Take a Pull.app"
resources="$app/Contents/Resources"
licenses="$resources/Licenses"

# the binary is built for the oldest macOS that the bundle allows
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw "$from/Info.plist")
export MACOSX_DEPLOYMENT_TARGET
case ${1:-} in
('')
    cargo build --release --locked -p takeapull-gui
    gui=target/release/takeapull-gui
    ;;
(--release)
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked --target "$target" -p takeapull-gui -p takeapull-cli
    done
    for file in takeapull-gui takeapull; do
        lipo -create -output "target/$file" \
            "target/aarch64-apple-darwin/release/$file" "target/x86_64-apple-darwin/release/$file"
    done
    codesign --force --sign - --identifier takeapull.cli target/takeapull
    codesign --verify --strict target/takeapull
    gui=target/takeapull-gui
    ;;
(*) echo "usage: scripts/bundle-macos.sh [--release]" >&2 && exit 2 ;;
esac
version=$(cargo pkgid --locked -p takeapull-gui | sed 's/.*[#@]//')

rm -rf "target/Take a Pull.app"
mkdir -p "$app/Contents/MacOS" "$licenses"
cp "$gui" "$app/Contents/MacOS/Take a Pull"

cp "$from/Info.plist" "$app/Contents/Info.plist"
plutil -insert CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
plutil -insert CFBundleVersion -string "$version" "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

swift "$from/icon.swift" target/AppIcon.iconset
iconutil --convert icns --output "$resources/AppIcon.icns" target/AppIcon.iconset

# the window "About Take a Pull" shows the credits
cp "$from/Credits.rtf" "$resources/Credits.rtf"
cp LICENSE "$licenses/Take a Pull, GPL-3.0.txt"
cp NOTICE "$licenses/Notice.txt"
cp crates/gui/fonts/OFL.txt "$licenses/Typeface, OFL-1.1.txt"
cp assets/LICENSE "$licenses/Rider, bike and trainer, CC-BY-SA-4.0.txt"
cp research/LICENSE "$licenses/Motion of the rider, CC-BY-4.0.txt"
scripts/crate-licenses.sh >"$licenses/Crates.txt"

# ad hoc, without a certificate: enough for the Mac that built it
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "$app, version $version, for macOS $MACOSX_DEPLOYMENT_TARGET or later"
