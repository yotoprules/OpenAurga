#!/bin/sh
# Builds the Linux program so that it runs on systems with this version of the C library or newer.
set -eu
cd "$(dirname "$0")/../.."
GLIBC=${GLIBC:-2.28}
[ -d target/linux/include ] || tools/linux/headers.sh
[ -f target/linux/ffmpeg/lib/libavcodec.a ] || GLIBC=$GLIBC tools/linux/ffmpeg.sh
export CFLAGS_x86_64_unknown_linux_gnu="-I$PWD/target/linux/include -fno-sanitize=undefined"
# Where SDL's build looks for the desktop's libraries, which it only loads when the program runs.
export CMAKE_INCLUDE_PATH="$PWD/target/linux/include" CMAKE_LIBRARY_PATH=/usr/lib/x86_64-linux-gnu
export PKG_CONFIG_ALLOW_CROSS=1
cargo zigbuild --release --locked -p openaurga-linux --target "x86_64-unknown-linux-gnu.$GLIBC" "$@"
