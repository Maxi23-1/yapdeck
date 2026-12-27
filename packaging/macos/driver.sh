#!/bin/sh
# Builds "Yapdeck Mic", the virtual microphone for macOS, into target/macos/YapdeckMic.driver.
#
# It is a renamed build of BlackHole (GPL-3.0, https://github.com/ExistentialAudio/BlackHole):
# a microphone other programs can pick, and a speaker that only Yapdeck plays into.
set -eu

commit=e2b22aaaba4e507a097131704bf96dabc004d9cf # v0.7.1
id=io.github.maxi23-1.yapdeck.mic
root=$(cd "$(dirname "$0")/../.." && pwd)
out="$root/target/macos"
driver="$out/YapdeckMic.driver"
source="$out/blackhole-$commit"

# Always fetched again: a build cache may bring the folder back without its files.
rm -rf "$source"
mkdir -p "$source"
curl -fsSL --retry 3 "https://github.com/ExistentialAudio/BlackHole/archive/$commit.tar.gz" |
  tar -xz -C "$source" --strip-components 1

rm -rf "$driver"
mkdir -p "$driver/Contents/MacOS" "$driver/Contents/Resources"
cp "$root/packaging/macos/driver.plist" "$driver/Contents/Info.plist"
cp "$root/app/icons/icon.icns" "$driver/Contents/Resources/YapdeckMic.icns"
cp "$source/LICENSE" "$driver/Contents/Resources/LICENSE"

# One sample rate, so that no program can switch it under the others' feet.
clang -bundle -O2 -arch arm64 -arch x86_64 -mmacosx-version-min=10.15 -Wno-everything \
  -framework CoreAudio -framework CoreFoundation -framework Accelerate \
  -DkDriver_Name='"Yapdeck"' \
  -DkHas_Driver_Name_Format=false \
  -DkPlugIn_BundleID="\"$id\"" \
  -DkPlugIn_Icon='"YapdeckMic.icns"' \
  -DkManufacturer_Name='"Yapdeck"' \
  -DkDevice_Name='"Yapdeck Mic"' -DkDevice_HasInput=1 -DkDevice_HasOutput=0 \
  -DkDevice2_Name='"Yapdeck"' -DkDevice2_HasInput=0 -DkDevice2_HasOutput=1 \
  -DkDevice2_IsHidden=false \
  -DkEnableVolumeControl=false \
  -DkCanBeDefaultSystemDevice=false \
  -DkSampleRates=48000 \
  -o "$driver/Contents/MacOS/YapdeckMic" "$source/BlackHole/BlackHole.c"

codesign --force --sign "${APPLE_SIGNING_IDENTITY:--}" "$driver"
echo "$driver"
