#!/usr/bin/env python3
"""Keeps the translations in the folder lang in step with the texts in the code.

    python3 tools/translations.py          adds new texts to the files, and takes out those that are gone
    python3 tools/translations.py check    only looks, and fails if something is missing or doesn't fit

A text is whatever the code gives to t(), tf!() or mark(). The English one is the key, so changing it
means that it has to be translated again.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LANG = ROOT / "lang"
STRING = r'"((?:[^"\\]|\\.)*)"'
CALL = re.compile(r"(?<![\w.])(?:t|tf!|mark)\(\s*" + STRING, re.S)
REGION = re.compile(r'name: ' + STRING)
BLANK = re.compile(r"\{\w+\}")


def plain(text):
    """What a string in the code stands for."""
    text = re.sub(r"\\\r?\n\s*", "", text)
    return re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t"}.get(m[1], m[1]), text, flags=re.S)


def quoted(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def texts():
    """Every text, with the files it is in."""
    found = {}
    files = sorted(ROOT.glob("crates/*/src/**/*.rs")) + sorted(ROOT.glob("android/app/src/main/kotlin/**/*.kt")) + sorted(ROOT.glob("ios/OpenAurga/*.swift"))
    for f in files:
        # The crate itself only has texts for its tests.
        if "openaurga-text" in f.parts:
            continue
        code = f.read_text(encoding="utf-8")
        code = re.sub(r"^\s*//.*$", "", code.split("\n#[cfg(test)]")[0], flags=re.M)
        for m in CALL.findall(code) + (REGION.findall(code) if f.name == "regions.rs" else []):
            places = found.setdefault(plain(m), [])
            # The iOS app shares most of its texts with the others, which say enough about where they are used.
            if f.name not in places and not (places and f.suffix == ".swift"):
                places.append(f.name)
    return found


def read(f):
    """The pairs of a file, and the lines before the first of them."""
    pairs, head, key, into = {}, [], None, None
    for line in f.read_text(encoding="utf-8").splitlines():
        m = re.match(r'(?:(msgid|msgstr) )?"(.*)"$', line.strip())
        if not m:
            if key is None:
                head.append(line)
            continue
        if m[1] == "msgid":
            key, into = plain(m[2]), "id"
        elif m[1] == "msgstr":
            pairs[key], into = plain(m[2]), "str"
        elif into == "id":
            key += plain(m[2])
        else:
            pairs[key] += plain(m[2])
    pairs.pop("", None)
    return pairs, "\n".join(head).rstrip()


def problems(code, pairs, found):
    for text in found:
        own = pairs.get(text, "")
        if not own:
            yield f"{code}: not translated: {text!r}"
        elif sorted(BLANK.findall(own)) != sorted(BLANK.findall(text)):
            yield f"{code}: other names in braces: {text!r} is {own!r}"
        elif own.count("\t") != text.count("\t") or own.count("\n") != text.count("\n"):
            yield f"{code}: other lines or tabs: {text!r} is {own!r}"
        elif (own != own.strip()) or (text[-1] == "." and own[-1] not in ".。।" ):
            yield f"{code}: ends differently: {text!r} is {own!r}"
    for text in pairs:
        if text not in found:
            yield f"{code}: no longer in the code: {text!r}"


def main():
    check = sys.argv[1:] == ["check"]
    found = texts()
    wrong = []
    for f in sorted(LANG.glob("*.po")):
        pairs, head = read(f)
        if not check:
            body = [f'#: {" ".join(places)}\nmsgid {quoted(text)}\nmsgstr {quoted(pairs.get(text, ""))}\n' for text, places in found.items()]
            facts = f'msgid ""\nmsgstr ""\n"Language: {f.stem}\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"\n'
            f.write_text(head + ("\n" if head else "") + facts + "\n" + "\n".join(body), encoding="utf-8")
            pairs = read(f)[0]
        wrong += problems(f.stem, pairs, found)
    print("\n".join(wrong[:200]))
    print(f"{len(found)} texts, {len(wrong)} problems")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
