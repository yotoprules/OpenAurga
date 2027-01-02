#!/bin/sh
# Builds the iOS app into target/OpenAurga.ipa. With the argument "test", then tries it in a simulator.
#
# Needs a Mac with Xcode 16 or newer, Rust with the targets below, and XcodeGen. The tests also need ffmpeg and OpenSSL.
# The app isn't signed for a device. Sideloading tools do that with the Apple account of whoever installs it.
set -eu
cd "$(dirname "$0")/../.."
export IPHONEOS_DEPLOYMENT_TARGET=16.0
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export VERSION
# A simulator runs programs for the Mac's own processor.
case $(uname -m) in
    arm64) SIM_TARGET=aarch64-apple-ios-sim SIM_ARCH=arm64 ;;
    *) SIM_TARGET=x86_64-apple-ios SIM_ARCH=x86_64 ;;
esac
export SIM_TARGET SIM_ARCH
out=target/ios

targets=aarch64-apple-ios
[ "${1:-}" != test ] || targets="$targets $SIM_TARGET"
for target in $targets; do cargo build --release --locked --target "$target" -p openaurga-ios; done

rm -rf ios/build "$out/Payload" target/OpenAurga.ipa
python3 tools/ios/strings.py ios/build/strings
xcodegen --quiet --spec ios/project.yml

xcodebuild build -quiet -project ios/OpenAurga.xcodeproj -scheme OpenAurga -configuration Release \
    -destination generic/platform=iOS -derivedDataPath "$out/derived" CODE_SIGNING_ALLOWED=NO
mkdir -p "$out/Payload"
cp -R "$out/derived/Build/Products/Release-iphoneos/OpenAurga.app" "$out/Payload/"
codesign --force --sign - "$out/Payload/OpenAurga.app"
(cd "$out" && zip -qry ../OpenAurga.ipa Payload)

if [ "${1:-}" = test ]; then
    : "${SIMULATOR:=platform=iOS Simulator,name=iPhone 16}"
    mkdir -p "$out/shots"
    [ -f "$out/clip.h264" ] || tools/ios/clip.sh "$out/clip.h264"
    python3 tests/mock_device.py "$out/clip.h264" --fps 10 > "$out/seen.json" &
    mock=$!
    # The app's log shows why something failed.
    trap 'kill $mock 2> /dev/null || true
        find ~/Library/Developer/CoreSimulator/Devices -name "openaurga-log*" -newer ios/build/Info.plist -exec cat {} + || true' EXIT
    TEST_RUNNER_SHOTS="$PWD/$out/shots" xcodebuild test -parallel-testing-enabled NO -project ios/OpenAurga.xcodeproj -scheme OpenAurga \
        -destination "$SIMULATOR" -derivedDataPath "$out/derived"
    kill $mock
    wait $mock || true
    python3 tests/ios_seen.py "$out/seen.json"
fi
