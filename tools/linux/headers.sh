#!/bin/sh
# Collects the headers SDL and FFmpeg need in target/linux/include, apart from the system's own C library
# headers, which would clash with those of the older C library the program is built for.
set -eu
cd "$(dirname "$0")/../.."
out=$PWD/target/linux/include
rm -rf "$out"
mkdir -p "$out"
for name in X11 xkbcommon EGL GLES2 GLES3 GL KHR va alsa pulse libdecor-0 gbm.h xf86drm.h xf86drmMode.h libdrm \
    dbus-1.0 pipewire-0.3 spa-0.2 ibus-1.0 glib-2.0; do
    ln -s "/usr/include/$name" "$out/$name"
done
for file in /usr/include/wayland-*; do
    ln -s "$file" "$out/"
done
# SDL makes a newer one of its own.
rm "$out/wayland-client-protocol.h"
