"""Collects the licences of everything built into the Windows program into THIRD-PARTY-LICENSES.txt.

Run it from the repository's folder after changing dependencies.
"""
import json, subprocess
from collections import defaultdict
from pathlib import Path

TARGET = "x86_64-pc-windows-gnu"
run = lambda *a: subprocess.run(a, stdout=subprocess.PIPE, text=True, check=True).stdout
packages = {(p["name"], p["version"]): p for p in json.loads(run("cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]}
tree = run("cargo", "tree", "-p", "openaurga-windows", "--target", TARGET, "-e", "normal", "--prefix", "none", "--format", "{p}")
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

line = "=" * 78
out = ["OpenAurga for Windows contains these libraries and fonts.\n", *listing, "Rust standard library: MIT OR Apache-2.0  https://github.com/rust-lang/rust"]
if missing:
    out.append("\nThese packages come without a licence file. The licence named above applies, with the text given below for other packages:\n" + ", ".join(missing))
for text, names in texts.items():
    out.append(f"\n{line}\n" + "\n".join(names) + f"\n{line}\n\n{text}")
Path("THIRD-PARTY-LICENSES.txt").write_text("\n".join(out) + "\n", encoding="utf8", newline="\n")
print(len(listing), "packages,", len(texts), "texts, without a file:", missing)
