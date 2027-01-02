"""Collects the licences of everything built into a program: THIRD-PARTY-LICENSES.txt for Windows, or
THIRD-PARTY-LICENSES-linux.txt, -android.txt and -ios.txt with the argument "linux", "android" or "ios".

Run it from the repository's folder after changing dependencies. For Linux, build with tools/linux/build.sh first.
"""
import json, subprocess, sys
from collections import defaultdict
from pathlib import Path

SYSTEM = (sys.argv[1:] or ["windows"])[0]
NAME, TARGET, OUT = {
    "windows": ("Windows", "x86_64-pc-windows-gnu", "THIRD-PARTY-LICENSES.txt"),
    "linux": ("Linux", "x86_64-unknown-linux-gnu", "THIRD-PARTY-LICENSES-linux.txt"),
    "ios": ("iOS", "aarch64-apple-ios", "THIRD-PARTY-LICENSES-ios.txt"),
    "android": ("Android", "aarch64-linux-android", "THIRD-PARTY-LICENSES-android.txt"),
}[SYSTEM]
PROGRAM = f"openaurga-{SYSTEM}"
run = lambda *a: subprocess.run(a, stdout=subprocess.PIPE, text=True, check=True).stdout
packages = {(p["name"], p["version"]): p for p in json.loads(run("cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]}
tree = run("cargo", "tree", "-p", PROGRAM, "--target", TARGET, "-e", "normal", "--prefix", "none", "--format", "{p}")
used = sorted({(n, v.lstrip("v")) for n, v in (line.split()[:2] for line in tree.splitlines())})

texts, listing, missing = defaultdict(list), [], []
for name, version in used:
    p = packages[name, version]
    if p["source"] is None:
        continue
    listing.append(f"{name} {version}: {p['license']}  {p['repository'] or ''}".rstrip())
    folder = Path(p["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"))]
    files += sorted((folder / "fonts").glob("*.txt")) if name == "epaint_default_fonts" else []
    if not files:
        missing.append(name)
    for f in files:
        texts[f.read_text(encoding="utf8", errors="replace").replace("\r\n", "\n").strip()].append(f"{name} {version} ({f.name})")

rust = Path(run("rustc", "--print", "sysroot").strip()) / "share/doc/rust/licenses"
for f in ("MIT.txt", "Apache-2.0.txt"):
    texts[(rust / f).read_text(encoding="utf8").strip()].append(f"Rust standard library ({f})")

if SYSTEM == "linux":
    source = Path("target/linux/src")
    sdl = next(Path(p["manifest_path"]).parent for (n, _), p in packages.items() if n == "sdl3-src")
    runtime = "https://raw.githubusercontent.com/AppImage/type2-runtime/20251108/LICENSE"
    for name, about, text in [
        ("SDL", "Zlib  https://libsdl.org", (sdl / "SDL/LICENSE.txt").read_text(encoding="utf8")),
        ("FFmpeg 8.1.4 (libavcodec and libavutil)", "LGPL-2.1-or-later  https://ffmpeg.org, built with tools/linux/ffmpeg.sh",
            (source / "FFmpeg/COPYING.LGPLv2.1").read_text(encoding="utf8")),
        ("nv-codec-headers 12.1.14.0", "MIT  https://github.com/FFmpeg/nv-codec-headers",
            (source / "nv-codec-headers/include/ffnvcodec/dynlink_loader.h").read_text(encoding="utf8").split("*/")[0].strip("/* \n")),
        ("AppImage runtime 20251108", "MIT  https://github.com/AppImage/type2-runtime", run("curl", "-fsSL", runtime)),
    ]:
        listing.append(f"{name}: {about}")
        texts[text.strip()].append(name)

if SYSTEM == "android":
    # The app itself uses nothing but Android and Kotlin's own library, which comes without a licence file.
    listing.append("Kotlin standard library: Apache-2.0  https://github.com/JetBrains/kotlin")
    texts[(rust / "Apache-2.0.txt").read_text(encoding="utf8").strip()].append("Kotlin standard library")

# The names of the countries in the files in lang.
ident = next(Path(p["manifest_path"]).parent for (n, _), p in packages.items() if n == "unicode-ident")
listing.append("Unicode CLDR (names of countries): Unicode-3.0  https://cldr.unicode.org")
texts[(ident / "LICENSE-UNICODE").read_text(encoding="utf8").strip()].append("Unicode CLDR")

line = "=" * 78
out = [f"OpenAurga for {NAME} contains these libraries{'' if SYSTEM in ('android', 'ios') else ' and fonts'}.\n", *listing, "Rust standard library: MIT OR Apache-2.0  https://github.com/rust-lang/rust"]
if missing:
    out.append("\nThese packages come without a licence file. The licence named above applies, with the text given below for other packages:\n" + ", ".join(missing))
for text, names in texts.items():
    out.append(f"\n{line}\n" + "\n".join(names) + f"\n{line}\n\n{text}")
Path(OUT).write_text("\n".join(out) + "\n", encoding="utf8", newline="\n")
print(len(listing), "packages,", len(texts), "texts, without a file:", missing)
