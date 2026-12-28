"""Runs openaurga-probe against mock_device.py. Needs ffmpeg, openssl and pexpect. Usage: run.py PROBE"""
import glob, json, os, re, signal, subprocess, sys, tempfile
import pexpect
here = os.path.dirname(os.path.abspath(__file__)); probe = os.path.abspath(sys.argv[1])
clip = os.path.join(tempfile.mkdtemp(), "c.h264")
subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=60:d=20", "-c:v", "libx264",
    "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-b:v", "20M", "-g", "9999", "-sc_threshold", "0", "-x264-params", "slices=1:aud=0", clip], check=True)

def case(name, args, codes=(), wait=0, full=True):
    d = tempfile.mkdtemp()
    m = subprocess.Popen([sys.executable, here + "/mock_device.py", clip, *args], stdout=subprocess.PIPE, text=True)
    p = pexpect.spawn(probe, ["--ip", "127.0.0.1", "--seconds", "4"], cwd=d, encoding="utf8", timeout=40)
    p.logfile_read = open(d + "/screen", "w")
    for c in codes: p.expect("Passcode"); p.sendline(c)
    if full:
        p.expect("playing\\. "); 
        if wait: pexpect.run(f"sleep {wait}")
        p.sendline("")
        p.expect("Run it"); p.sendline("y"); p.expect("Did Caps"); p.sendline("y")
    p.expect("Enter to close"); p.sendline(""); p.expect(pexpect.EOF)
    m.send_signal(signal.SIGTERM); seen = json.loads(m.communicate()[0])
    rep = open(glob.glob(d + "/*report.txt")[0]).read(); screen = open(d + "/screen").read()
    print(f"== {name}\n{rep}\nmock: {seen}\n", flush=True)
    for c in codes: assert c not in rep and c not in screen
    assert "SECRET" not in rep
    if full:
        rates = [float(x) for x in re.findall(r"([\d.]+) frames per second", rep)]
        assert 28 < rates[0] < 32 and 56 < rates[1] < 64, rates
        assert " 0 bad" in rep and "4 of 4" in rep and "keyframe within 2 s = true" in rep
        assert seen["timeouts"] == 0 and seen["commands"][-1] == [4, 0]
        assert [c[0] for c in seen["commands"]] == [7, 1, 2, 5, 4, 5, 4], seen["commands"]
        assert seen["inputs"] == ["0c0008010000390000000000", "0c0008010000000000000000"] * 2
        e = subprocess.run(["ffmpeg", "-v", "error", "-i", glob.glob(d + "/*.h264")[0], "-f", "null", "-"], stderr=subprocess.PIPE, text=True).stderr
        print("decoder messages:", e[:300] or "none")
    return rep, seen

case("no passcode, idle 6 s at the prompt", [], wait=6)
case("wrong then right passcode, 5% loss", ["--passcode", "hunter22x", "--loss", "0.05"], ["badcode9", "hunter22x"])
r, _ = case("three wrong passcodes", ["--passcode", "hunter22x"], ["bad1code", "bad2code", "bad3code"], full=False); assert "not accepted" in r
r, _ = case("account needed", ["--status", "3"], full=False); assert "account" in r
case("no discovery reply", ["--no-discovery"])
print("ALL PASSED")
