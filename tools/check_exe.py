"""Fails if the linker has damaged a 64-bit Windows program: python3 tools/check_exe.py openaurga.exe

Rust 1.101 with a GNU linker older than 2.44 marks parts of instructions as 32-bit addresses. Windows then changes
them when it loads the program somewhere else in memory, which is nearly always, and the program crashes at once.
Wine loads it where it was linked for, so it runs there. https://github.com/rust-lang/rust/issues/168322
"""
import struct, sys

data = open(sys.argv[1], "rb").read()
number = lambda kind, at: struct.unpack_from("<" + kind, data, at)
header = number("I", 60)[0]
assert data[header : header + 4] == b"PE\0\0" and number("H", header + 24)[0] == 0x20B, "not a 64-bit Windows program"
sections = header + 24 + number("H", header + 20)[0]
start, size = number("II", header + 24 + 112 + 5 * 8)
assert size, "it can't be loaded anywhere else in memory"
for i in range(number("H", header + 6)[0]):
    length, address, stored, place = number("IIII", sections + 40 * i + 8)
    if address <= start < address + max(length, stored):
        at = place + start - address
        break
end, good, bad = at + size, 0, 0
while at < end:
    page, length = number("II", at)
    assert length >= 8, "the list of addresses is damaged"
    for i in range(8, length, 2):
        kind = number("H", at + i)[0] >> 12
        good += kind == 10
        bad += kind not in (0, 10)
    at += length
print(f"{good} good addresses, {bad} damaged ones")
sys.exit(bad > 0 or good == 0)
