"""A stand-in for an AURGA device, written from docs/protocol.md.

mock_device.py VIDEO.h264 [--passcode X] [--loss 0.05] [--no-discovery] [--status N] [--bind IP] [--stall 3,2] [--hdmi 3] [--fps 60] [--stuck 2] [--unsettled 2.5]
Sends --fps frames per second (default 30) until the client asks for 60. Prints what it saw as JSON on SIGTERM.
"""
import argparse, hashlib, json, math, random, re, signal, socket, struct, subprocess, sys, time

ap = argparse.ArgumentParser()
ap.add_argument("video"); ap.add_argument("--passcode", default="")
ap.add_argument("--loss", type=float, default=0); ap.add_argument("--no-discovery", action="store_true")
ap.add_argument("--status", type=int); ap.add_argument("--bind", default="127.0.0.1")
ap.add_argument("--stall", help="START,LENGTH in seconds: go silent and forget the client")
ap.add_argument("--pointer", type=float, help="VIDEO holds two stills; show the one for the half the mouse is in, after this many seconds")
ap.add_argument("--fps", type=int, default=30)
ap.add_argument("--hdmi", type=float, help="report a new HDMI signal after this many seconds")
ap.add_argument("--stuck", type=float, help="after this many seconds stop streaming but go on answering, until a client on another port has waited for the old one to be quiet for 4 seconds")
ap.add_argument("--unsettled", type=float, help="after --stall, get stuck as with --stuck if a stream runs this many seconds after the return")
a = ap.parse_args()
began = None
rnd = random.Random(1)

raw = open(a.video, "rb").read()
units = [b"\0\0\0\1" + n for n in re.split(rb"\x00\x00\x00?\x01", raw)[1:]]
sets = b"".join(u for u in units if u[4] & 31 in (7, 8))
sets = sets[:len(sets) // max(1, sum(u[4] & 31 == 7 for u in units))]
frames, cur, KEY = [], b"", []
for u in units:                       # one access unit per slice (encoded with slices=1)
    cur += u
    if u[4] & 31 in (1, 5): frames.append(cur); cur = b""; KEY.append(u[4] & 31 == 5)

disc = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); disc.bind((a.bind, 32469))
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind((a.bind, 36459))
s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4 << 20)
for x in (disc, s): x.setblocking(False)
seen = dict(commands=[], inputs=[], handshakes=[], sent=0, acked=0, echoes={}, dropped=0, timeouts=0, wakes=0, pasted=[])

def finish(*_): print(json.dumps(seen), flush=True); sys.exit()
signal.signal(signal.SIGTERM, finish)

def decrypt(nonce, data):
    k = bytearray(nonce); k[2], k[11] = k[11], k[2]; k[5], k[6] = k[6], k[5]; k[9] ^= 255
    return subprocess.run(["openssl", "enc", "-d", "-aes-128-ctr", "-K", k.hex(), "-iv",
        "a2b400aea391e64003f0d4eea29d765b"], input=data, stdout=subprocess.PIPE, check=True).stdout

def pkt(kind, no, body=b"", total=0, pid=0, invert=False):
    if invert: body = bytes(255 - b for b in body); kind |= 128
    return b"RHVA" + struct.pack("<BBHHIH", 3, kind, total, pid, no, len(body)) + body

def send(d):
    if rnd.random() < a.loss: seen["dropped"] += 1
    else: s.sendto(d, client)

moves, half = [], 0
TONE = b"".join(struct.pack("<hh", *[int(8000 * math.sin(2 * math.pi * 500 * i / 48000))] * 2) for i in range(480))
audio_at = audio_no = 0
client, streaming, fps, fno, at, nextt, pend = None, False, a.fps, 0, 0, 0, {}
last, done, status_no, lat_t, last_input = 0, {}, 100, 0, 0
pending_status = {}
back = None; stuck, heard = None, {}               # the port that gets no stream, and when each was last heard
while True:
    now = time.monotonic()
    if streaming and began is None: began = now
    if a.stall and began and now - began > float(a.stall.split(",")[0]):
        end = began + sum(map(float, a.stall.split(",")))
        while time.monotonic() < end:
            time.sleep(.01)
            for x in (s, disc):
                try: x.recvfrom(4096)
                except BlockingIOError: pass
        a.stall = None; streaming = False; pend = {}; pending_status = {}; last_input = 0; at = 7; back = time.monotonic(); continue
    if a.stuck and began and now - began > a.stuck: a.stuck = None; stuck = client; seen["stuck"] = []
    if a.unsettled and back and now - back > a.unsettled:
        back = None
        if streaming: stuck = client; seen["stuck"] = []
    if stuck and client != stuck and now - heard[stuck] > 4:
        seen["stuck"].append("freed"); stuck = None; at = 0; pend = {}
    if a.hdmi and began and now - began > a.hdmi:
        a.hdmi = None; status_no += 1; at = 7; pend = {}
        pending_status[20, status_no] = pkt(20, status_no, sets, pid=1)
    try:
        d, src = disc.recvfrom(2048)
        assert re.fullmatch(rb"mdc\[\d+\]=\d{13}\|0", d), d
        if not a.no_discovery:
            disc.sendto(b'mds="Mock AURGA" id="53ec4e71d0000000" model="1" ip="127.0.0.1" build="321" '
                        b'version="2.1.0.4" secured="1" flags="4" account="SECRETACCOUNT"', src)  # also without a passcode, like the real one
    except BlockingIOError: pass
    for _ in range(500):
        try: d, src = s.recvfrom(4096)
        except BlockingIOError: break
        if rnd.random() < a.loss: seen["dropped"] += 1; continue
        client, last = src, now; heard[src] = now
        while d:
            if d[4] == 2:                 # Wake on LAN has its own packet
                assert d[5] == 0x6e and len(d) == 61, d
                seen["wakes"] += 1; break
            magic, ver, kind, total, pid, no, size = struct.unpack("<4sBBHHIH", d[:16])
            assert magic == b"RHVA" and ver == 3
            body = d[16:16 + size]; d = d[16 + size:]
            if kind & 128: body = bytes(255 - b for b in body); kind &= 127
            if kind == 4:
                if no not in done:
                    assert len(body) == 49
                    code = decrypt(body[1:17], body[17:33]).rstrip(b"\0").decode("latin1") if body[0] else ""
                    ok = code == a.passcode
                    seen["handshakes"].append([body[0], ok])
                    st = a.status if a.status is not None else (0 if ok else (2 if body[0] else 1))
                    r = bytearray(66); r[1] = st
                    if st == 0:
                        r[2] = 1; r[3] = 2; r[4:6] = struct.pack("<H", 48000); r[6] = 1; r[7] = len(sets)
                        r[8:8 + len(sets)] = sets
                    done[no] = bytes(r)
                    if stuck: seen["stuck"].append("old port" if src == stuck else "new port")
                send(pkt(4, no, done[no]))
            elif kind == 5: streaming = True; send(pkt(5, no)); nextt = nextt or now
            elif kind == 8:
                if body[0] == 9:
                    n = struct.unpack("<H", body[1:3])[0]
                    assert size == n + 3
                    if ("c", no) not in done: seen["pasted"].append(body[3:].decode("ascii"))
                else: assert size == 65
                if ("c", no) not in done:
                    done["c", no] = 1; seen["commands"].append([body[0], body[1]])
                    if body[0] == 4: fps = body[1] or a.fps
                    if body[0] == 5:
                        at = next((i for i in range(len(frames)) if KEY[(at + i) % len(frames)]), 0) + at
                send(pkt(8, no))
            elif kind == 3:
                if no != last_input:
                    last_input = no; seen["inputs"].append(body.hex())
                    if a.pointer is not None and body[3] == 4: moves.append((now + a.pointer, struct.unpack("<H", body[5:7])[0] >= 16384))
                send(pkt(3, no))
            elif kind == 2:
                assert size == 4 and total == 0
                if no in pend:
                    bits = struct.unpack("<I", body)[0]
                    for i in range(32):
                        if bits >> i & 1: pend[no][1].pop((pid & ~31) + i, None)
                    if not pend[no][1]: del pend[no]; seen["acked"] += 1
            else:
                assert size == 0; seen["echoes"][str(kind)] = seen["echoes"].get(str(kind), 0) + 1
                pending_status.pop((kind, no), None)
    if streaming and now - last > 4: seen["timeouts"] += 1; streaming = False
    if stuck: nextt = now; time.sleep(.0005); continue
    if streaming and now >= nextt:
        nextt = max(nextt + 1 / fps, now - .1)
        while moves and moves[0][0] <= now: half = moves.pop(0)[1]
        if a.pointer is not None: at = int(half)
        f = frames[at % len(frames)]; at += 1; fno += 1
        seen["sent"] += 1; f += hashlib.md5(f).digest(); n = -(-len(f) // 1200)
        bl = {i: pkt(2, fno, f[i*1200:i*1200+1200], n | 0x8000, i) for i in range(n)}
        for b in bl.values(): send(b)
        for g in range(0, n, 32):
            c = min(32, n - g); x = 0
            for i in range(g, g + c): x ^= int.from_bytes(f[i*1200:i*1200+1200].ljust(1200, b"\0"), "big")
            send(pkt(22, fno, struct.pack("<HHHI", g, c, 1200, len(f)) + x.to_bytes(1200, "big"), n | 0x8000, 0))
        pend[fno] = [now, bl]
    if streaming:
        audio_at = max(audio_at, now - .05)
        while audio_at <= now:            # 10 ms of a 500 Hz tone
            audio_at += .01; audio_no += 1; send(pkt(1, audio_no, TONE))
        for no, p in list(pend.items()):
            if now - p[0] > .02:
                p[0] = now
                for b in p[1].values(): send(b)
            if no < fno - 30: del pend[no]
        if now - lat_t > .5:
            lat_t = now; status_no += 1
            pending_status[6, status_no] = pkt(6, status_no, struct.pack("<4I", 1000, 2000, 500, 3000))
            for p in pending_status.values(): send(p)
    time.sleep(.0005)
