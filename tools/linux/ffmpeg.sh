#!/bin/sh
# Builds the few parts of FFmpeg that OpenAurga for Linux uses, as static libraries in target/linux/ffmpeg.
# Needs git, make, nasm, zig (pip install ziglang) and the headers from headers.sh.
set -eu
cd "$(dirname "$0")/../.."
root=$PWD/target/linux
GLIBC=${GLIBC:-2.28}

# Fetches one exact commit, so nobody can swap the source.
fetch() {
    [ -d "$root/src/$1" ] && return
    mkdir -p "$root/src/$1.part"
    git -C "$root/src/$1.part" init -q
    git -C "$root/src/$1.part" fetch -q --depth 1 "https://github.com/FFmpeg/$1" "$2"
    git -C "$root/src/$1.part" checkout -q FETCH_HEAD
    mv "$root/src/$1.part" "$root/src/$1"
}
fetch FFmpeg b591b1fc0f69af869a2462963b96ef8aeeb456b6           # n8.1.4
fetch nv-codec-headers 1889e62e2d35ff7aa9baca2bceb14f053785e6f1 # n12.1.14.0

make -C "$root/src/nv-codec-headers" PREFIX="$root/nv" install >/dev/null

mkdir -p "$root/bin" "$root/build" "$root/lib"
printf '#!/bin/sh\nexec python3 -m ziglang cc -target x86_64-linux-gnu.%s -fno-sanitize=undefined "$@"\n' "$GLIBC" >"$root/bin/cc"
printf '#!/bin/sh\nexec python3 -m ziglang ar "$@"\n' >"$root/bin/ar"
printf '#!/bin/sh\nexec python3 -m ziglang ranlib "$@"\n' >"$root/bin/ranlib"
chmod +x "$root/bin/"*
# Only for configure's checks. The program loads libva when it runs, if the computer has it.
for lib in libva.so libva-drm.so; do
    ln -sf "/usr/lib/x86_64-linux-gnu/$lib" "$root/lib/$lib"
done

cd "$root/build"
PKG_CONFIG_PATH=$root/nv/lib/pkgconfig "$root/src/FFmpeg/configure" \
    --prefix="$root/ffmpeg" --cc="$root/bin/cc" --ar="$root/bin/ar" --ranlib="$root/bin/ranlib" \
    --extra-cflags="-I$root/include" --extra-ldflags="-L$root/lib -Wl,--allow-shlib-undefined" \
    --enable-static --disable-shared --enable-pic --disable-debug \
    --disable-autodetect --disable-everything --disable-programs --disable-doc --disable-network \
    --disable-avdevice --disable-avformat --disable-avfilter --disable-swscale --disable-swresample \
    --enable-decoder=h264,hevc --enable-vaapi --enable-ffnvcodec --enable-cuda --enable-nvdec \
    --enable-hwaccel=h264_vaapi,hevc_vaapi,h264_nvdec,hevc_nvdec
# Zig's C library has this function but not its header.
sed -i 's/^#define HAVE_SYSCTL 1/#define HAVE_SYSCTL 0/' config.h
make -j"$(nproc)" >/dev/null
make install >/dev/null
