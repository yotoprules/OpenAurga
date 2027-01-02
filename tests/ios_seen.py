"""Checks what mock_device.py saw of the iOS app's own test. Usage: ios_seen.py SEEN.json"""
import json, sys

seen = json.load(open(sys.argv[1]))
print({k: v for k, v in seen.items() if k != "inputs"}, len(seen["inputs"]), "inputs")
inputs = seen["inputs"]
assert seen["sent"] > 200 and seen["acked"] > 0.9 * seen["sent"], "the picture"
assert "0c0008010000040000000000" in inputs and inputs[-1].endswith("00" * 7), "the key A"
mouse = {i for i in inputs if int(i[6:8], 16) == 4}
assert len(mouse) > 5, "the pointer"
