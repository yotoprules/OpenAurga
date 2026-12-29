"""Runs a session with automatic bandwidth through a complex scene of mock_device.py. Needs ffmpeg and openssl.

Usage: bandwidth.py WATCH, where WATCH is the built example of openaurga-client. Takes 45 seconds.
"""
import json, os, re, signal, subprocess, sys, tempfile, time
here = os.path.dirname(os.path.abspath(__file__)); watch = os.path.abspath(sys.argv[1]); d = tempfile.mkdtemp()
clip, out = d + "/c.h264", d + "/out.h264"
subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=60:d=4", "-c:v", "libx264", "-preset", "ultrafast",
    "-pix_fmt", "yuv420p", "-b:v", "600k", "-g", "60", "-x264-params", "slices=1:aud=0", clip], check=True)
m = subprocess.Popen([sys.executable, here + "/mock_device.py", clip, "--fps", "60", "--busy", "12,14"], stdout=subprocess.PIPE, text=True)
time.sleep(1)
said = subprocess.run([watch, "127.0.0.1", "42", out, "", "4"], capture_output=True, text=True, check=True).stdout
m.send_signal(signal.SIGTERM); seen = json.loads(m.communicate()[0])
print("\n".join(l for l in said.splitlines() if "delivered" not in l)); print(seen["qualities"], "skipped", seen["skipped"], "sent", seen["sent"])
assert [q for _, q in seen["qualities"]] == [2, 1, 2], seen["qualities"]
down, up = (t for t, _ in seen["qualities"][1:])
assert 12 < down < 18 and 26 < up < 36, (down, up)
assert said.count("\nstream") == 1, "a switch must not start the decoder over"
assert all(int(g) < 250 for g in re.findall(r"gap of (\d+)", said)), "a switch must not stop the picture"
e = subprocess.run(["ffmpeg", "-v", "error", "-i", out, "-f", "null", "-"], stderr=subprocess.PIPE, text=True).stderr
assert not e, e[:500]
print("PASSED")
