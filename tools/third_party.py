"""Collects the licences of everything built into a program: THIRD-PARTY-LICENSES.txt for Windows, and
THIRD-PARTY-LICENSES-linux.txt with the argument "linux".

Run it from the repository's folder after changing dependencies. For Linux, build with tools/linux/build.sh first.
"""
import json, subprocess, sys
from collections import defaultdict
from pathlib import Path

LINUX = sys.argv[1:] == ["linux"]
TARGET = "x86_64-unknown-linux-gnu" if LINUX else "x86_64-pc-windows-gnu"
PROGRAM = "openaurga-linux" if LINUX else "openaurga-windows"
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

if LINUX:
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

line = "=" * 78
out = [f"OpenAurga for {'Linux' if LINUX else 'Windows'} contains these libraries and fonts.\n", *listing, "Rust standard library: MIT OR Apache-2.0  https://github.com/rust-lang/rust"]
if missing:
    out.append("\nThese packages come without a licence file. The licence named above applies, with the text given below for other packages:\n" + ", ".join(missing))
for text, names in texts.items():
    out.append(f"\n{line}\n" + "\n".join(names) + f"\n{line}\n\n{text}")
Path("THIRD-PARTY-LICENSES-linux.txt" if LINUX else "THIRD-PARTY-LICENSES.txt").write_text("\n".join(out) + "\n", encoding="utf8", newline="\n")
print(len(listing), "packages,", len(texts), "texts, without a file:", missing)
