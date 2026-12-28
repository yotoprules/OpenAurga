#!/bin/sh
# Packs the program that build.sh made into target/OpenAurga-x86_64.AppImage. Needs curl and mksquashfs.
set -eu
cd "$(dirname "$0")/../.."
root=$PWD/target/linux
folder=$root/AppDir
runtime=$root/appimage-runtime

# The part that unpacks and starts an AppImage. It brings everything it needs itself.
address=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
check="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $runtime"
echo "$check" | sha256sum -c --status 2>/dev/null || curl -fsSL -o "$runtime" "$address"
echo "$check" | sha256sum -c --quiet

rm -rf "$folder"
install -D target/x86_64-unknown-linux-gnu/release/openaurga-linux "$folder/usr/bin/openaurga"
install -Dm644 assets/openaurga.desktop "$folder/usr/share/applications/openaurga.desktop"
install -Dm644 assets/icon-512.png "$folder/usr/share/icons/hicolor/512x512/apps/openaurga.png"
for file in LICENSE NOTICE.md THIRD-PARTY-LICENSES-linux.txt; do
    install -Dm644 "$file" "$folder/usr/share/doc/openaurga/$file"
done
# AppImages have these at the top, for the programs that add them to the menu.
ln -s usr/bin/openaurga "$folder/AppRun"
ln -s usr/share/applications/openaurga.desktop "$folder/openaurga.desktop"
ln -s usr/share/icons/hicolor/512x512/apps/openaurga.png "$folder/openaurga.png"
ln -s openaurga.png "$folder/.DirIcon"

mksquashfs "$folder" "$root/files.squashfs" -noappend -root-owned -comp zstd -quiet -no-progress
cat "$runtime" "$root/files.squashfs" >target/OpenAurga-x86_64.AppImage
chmod +x target/OpenAurga-x86_64.AppImage
ls -l target/OpenAurga-x86_64.AppImage
