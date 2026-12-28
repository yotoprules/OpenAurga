#!/bin/sh
# Builds the Android app into target/OpenAurga.apk.
#
# Needs JDK 17 or newer, and ANDROID_HOME with the packages in tools/android/packages.txt.
# Set OPENAURGA_KEYSTORE and OPENAURGA_KEYSTORE_PASSWORD to sign it for publishing.
set -eu
cd "$(dirname "$0")/../.."
ndk="$ANDROID_HOME/$(sed -n 's/^ndk;/ndk\//p' tools/android/packages.txt)"
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
api=26
out=target/android

rm -rf "$out/lib" "$out/assets"
for pair in arm64-v8a:aarch64-linux-android armeabi-v7a:armv7-linux-androideabi x86_64:x86_64-linux-android; do
    abi=${pair%%:*}
    target=${pair#*:}
    clang="$bin/$(echo "$target" | sed 's/^armv7-/armv7a-/')$api-clang"
    upper=$(echo "$target" | tr 'a-z-' 'A-Z_')
    lower=$(echo "$target" | tr - _)
    env "CARGO_TARGET_${upper}_LINKER=$clang" "CC_$lower=$clang" "AR_$lower=$bin/llvm-ar" \
        cargo build --release --locked --target "$target" -p openaurga-android
    mkdir -p "$out/lib/$abi"
    cp "target/$target/release/libopenaurga.so" "$out/lib/$abi/"
done

mkdir -p "$out/assets"
cp LICENSE NOTICE.md THIRD-PARTY-LICENSES-android.txt "$out/assets/"

cd android
./gradlew --console=plain testDebugUnitTest lintRelease assembleRelease
cp app/build/outputs/apk/release/app-release.apk ../target/OpenAurga.apk
