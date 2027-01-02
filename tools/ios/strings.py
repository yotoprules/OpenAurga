#!/usr/bin/env python3
"""Writes the texts that iOS itself shows, when it asks for permissions, in every language.

    python3 tools/ios/strings.py OUTPUT_FOLDER

They are in `Purposes` in ios/OpenAurga/Model.swift, and translated like all others in the folder lang.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import translations

code = (ROOT / "ios/OpenAurga/Model.swift").read_text(encoding="utf-8")
purposes = {k: translations.plain(v) for k, v in re.findall(r"static let (NS\w+) = mark\(" + translations.STRING, code)}
assert len(purposes) == 2, purposes
languages = {"en": {}} | {f.stem: translations.read(f)[0] for f in translations.LANG.glob("*.po")}
for name, words in languages.items():
    folder = Path(sys.argv[1]) / f"{name}.lproj"
    folder.mkdir(parents=True, exist_ok=True)
    lines = [f'"{k}" = {translations.quoted(words.get(v) or v)};\n' for k, v in purposes.items()]
    (folder / "InfoPlist.strings").write_text("".join(lines), encoding="utf-8")
