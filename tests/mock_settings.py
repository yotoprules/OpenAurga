"""The settings of a stand-in for an AURGA device, over TCP and over Bluetooth, written from docs/protocol.md.

mock_settings.py [--passcode X] [--bind IP] [--bluetooth]
Bluetooth needs a D-Bus of its own as the system bus: see tests/settings.sh. Prints what it saw as JSON on SIGTERM.
"""
import argparse, hashlib, json, re, signal, socket, struct, subprocess, sys, threading, time

KEYS = dict(login=([(0, 4), (7, 9)], 11), answer=([(0, 4), (7, 9)], 6), change=([(7, 10), (2, 5)], 3))
MAC = "00:11:22:33:44:55"

def crypt(nonce, data, use):
    k = bytearray(nonce); swaps, flip = KEYS[use]
    for a, b in swaps: k[a], k[b] = k[b], k[a]
    k[flip] ^= 255
    if not data: return b""
    return subprocess.run(["openssl", "enc", "-aes-128-ctr", "-K", k.hex(), "-iv", "a2b400aea391e64003f0d4eea29d765b"],
        input=data, stdout=subprocess.PIPE, check=True).stdout

class Box:
    def __init__(self, passcode="", ip="127.0.0.1"):
        self.passcode, self.home = passcode, ip
        self.f = dict(name="Mock AURGA", network_password="hotspot123", country="GB", channel="36",
            auto_disable_hotspot="0", wol_mac="", wol_port="0")
        self.ssid, self.bssid, self.ip, self.speed, self.wg, self.build = "", "", "0.0.0.0", "1", "", 241101000000
        self.seen, self.image = [], None

    def answer(self, line):
        m = re.fullmatch(r'((?:get |set )?\w+) key="([0-9a-f]*)"((?: \w+="[^"]*")*) ?\n?', line)
        assert m, line
        name, key = m[1], bytes.fromhex(m[2])
        v = dict(re.findall(r'(\w+)="([^"]*)"', m[3]))
        code = crypt(key[:16], key[16:], "login").decode("latin1")
        ok = code == self.passcode
        self.seen.append([name, ok])
        if not ok: return 'rc="2"'
        text = lambda k: bytes.fromhex(v[k]).decode()
        if name == "get device_info":
            nonce = hashlib.md5(str(time.time()).encode()).digest()
            f = dict(self.f, name=self.f["name"].encode().hex(), network_password=self.f["network_password"].encode().hex())
            f.update(id="53ec4e71d0000000", version="5.0.0.0", build=self.build, ssid=self.ssid.encode().hex(), bssid=self.bssid,
                ip=self.ip, apip="192.168.11.1", hid_speed=self.speed, wireguard=int(bool(self.wg)),
                key=(nonce + crypt(nonce, self.passcode.encode(), "answer")).hex())
            return 'rc="0" ' + " ".join(f'{k}="{x}"' for k, x in f.items())
        if name == "set device_info":
            assert set(v) == set(self.f) | {"device_passcode"}, v
            self.passcode = crypt(key[:16], bytes.fromhex(v["device_passcode"]), "change").decode()
            self.f = {k: text(k) if k in ("name", "network_password") else v[k] for k in self.f}
        elif name == "get wlan_ap_list":
            nets = [("Home", MAC, 1, 80, 40), ("Caf\u00e9", "00:11:22:33:44:66", 0, 35, 6), ("", MAC, 1, 9, 1)]
            return " ".join(f'ssid="{n.encode().hex()}" bssid="{b}" secured="{s}" signal="{q}" channel="{c}"' for n, b, s, q, c in nets)
        elif name == "set access_point":
            self.join = {k: text(k) if k in ("ssid", "password") else x for k, x in v.items()}
            if self.join["ssid"] != "Home" or self.join["password"] == "password1":
                self.ssid, self.bssid, self.ip = self.join["ssid"], v["bssid"], v["ip"] or self.home
        elif name == "remove_access_point":
            assert v["ssid"] == self.ssid.encode().hex() and v["bssid"] == self.bssid; self.ssid = self.bssid = ""; self.ip = "0.0.0.0"
        elif name == "set hid_speed": self.speed = v["speed"]
        elif name == "set wireguard": self.wg = text("config")
        elif name == "factory_reset": self.__init__("", self.home)
        elif name == "update_firmware": threading.Thread(target=self.firmware, daemon=True).start(); time.sleep(.1)
        elif name not in ("scan_network", "reboot"): return 'rc="1"'
        return 'rc="0"'

    def firmware(self):
        s = socket.create_server((self.home, 13579)); c, _ = s.accept(); s.close(); d = b""
        while part := c.recv(1 << 16): d += part
        size, md5 = struct.unpack("<I", d[:4])[0], d[4:20]
        self.image = [size, len(d) - 20 == size and hashlib.md5(d[20:]).digest() == md5]
        if self.image[1]: self.build = 261116115828

def serve_tcp(box, ip):
    s = socket.create_server((ip, 32465))
    while True:
        c, _ = s.accept(); d = b""
        c.settimeout(5)
        try:
            while not d.endswith(b"\n"):
                p = c.recv(4096)
                if not p: break
                d += p
            if d: c.sendall(box.answer(d.decode()).encode() + b"\n")
        except (OSError, AssertionError) as e: box.seen.append(["error", repr(e)])
        c.close()

def serve_bluez(box):
    import dbus, dbus.service, dbus.mainloop.glib
    from gi.repository import GLib
    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    bus = dbus.SystemBus(); keep = dbus.service.BusName("org.bluez", bus)
    A, D = "/org/bluez/hci0", "/org/bluez/hci0/dev_53_EC_4E_71_D0_00"; C = D + "/service0010/char0011"
    state = dict(scan=False, tries=0, connected=False, data=b"")
    advert = bytes.fromhex("0102" "53ec4e71d0000000" "00000000" "c0a80b01") + bytes(5)
    def objects():
        o = {A: {"org.bluez.Adapter1": {"Powered": dbus.Boolean(True)}}}
        d = {"Name": "Mock AURGA", "ServicesResolved": dbus.Boolean(state["connected"]),
            "ManufacturerData": dbus.Dictionary({dbus.UInt16(0x5351): dbus.ByteArray(advert)}, signature="qv")}
        if state["scan"]: d["RSSI"] = dbus.Int16(-55)
        o[D] = {"org.bluez.Device1": d}
        o[D + "_other"] = {"org.bluez.Device1": {"Name": "Headphones", "RSSI": dbus.Int16(-40)}}
        if state["connected"]:
            o[C] = {"org.bluez.GattCharacteristic1": {"UUID": "00009ab0-0000-1000-8000-00805f9b34fb", "Flags": dbus.Array(["write", "notify"], signature="s")}}
        return {dbus.ObjectPath(p): {i: dbus.Dictionary(v, signature="sv") for i, v in x.items()} for p, x in o.items()}
    class Failed(dbus.DBusException): _dbus_error_name = "org.bluez.Error.Failed"
    class Root(dbus.service.Object):
        @dbus.service.method("org.freedesktop.DBus.ObjectManager", out_signature="a{oa{sa{sv}}}")
        def GetManagedObjects(self): return objects()
    class Adapter(dbus.service.Object):
        @dbus.service.method("org.bluez.Adapter1", in_signature="a{sv}")
        def SetDiscoveryFilter(self, f): box.seen.append(["filter", str(f["Transport"])])
        @dbus.service.method("org.bluez.Adapter1")
        def StartDiscovery(self): state["scan"] = True
        @dbus.service.method("org.bluez.Adapter1")
        def StopDiscovery(self): state["scan"] = False
    class Device(dbus.service.Object):
        @dbus.service.method("org.bluez.Device1")
        def Connect(self):
            assert not state["scan"], "still searching"
            state["tries"] += 1
            if state["tries"] == 1: raise Failed("le-connection-abort-by-local")
            state["connected"] = True; box.seen.append(["bluetooth connected", True])
        @dbus.service.method("org.bluez.Device1")
        def Disconnect(self): state["connected"] = False; box.seen.append(["bluetooth disconnected", True])
    class Char(dbus.service.Object):
        @dbus.service.method("org.bluez.GattCharacteristic1")
        def StartNotify(self): pass
        @dbus.service.method("org.bluez.GattCharacteristic1", in_signature="aya{sv}", byte_arrays=True)
        def WriteValue(self, v, how):
            v = bytes(v); assert how["type"] == "request" and len(v) == (v[0] & 63) + 1 <= 20
            state["data"] = (b"" if v[0] & 64 else state["data"]) + v[1:]
            if v[0] & 128: threading.Thread(target=self.reply, args=(state["data"].decode(),)).start()
        def reply(self, line):
            try: d = b"\x0f\0\0\0" + box.answer(line).encode()
            except AssertionError as e: return box.seen.append(["error", repr(e)])
            parts = [d[i:i + 19] for i in range(0, len(d), 19)]
            for i, p in enumerate(parts):
                head = len(p) | (64 if i == 0 else 0) | (128 if i == len(parts) - 1 else 0)
                GLib.idle_add(self.tell, bytes([head]) + p)
        def tell(self, v):
            self.PropertiesChanged("org.bluez.GattCharacteristic1", {"Value": dbus.ByteArray(v)}, [])
        @dbus.service.signal("org.freedesktop.DBus.Properties", signature="sa{sv}as")
        def PropertiesChanged(self, interface, changed, gone): pass
    keep = [keep, Root(bus, "/"), Adapter(bus, A), Device(bus, D), Char(bus, C)]
    GLib.MainLoop().run()

if __name__ == "__main__":
    ap = argparse.ArgumentParser(); ap.add_argument("--passcode", default=""); ap.add_argument("--bind", default="127.0.0.1")
    ap.add_argument("--bluetooth", action="store_true"); a = ap.parse_args()
    box = Box(a.passcode, a.bind)
    def finish(*_):
        print(json.dumps({k: v for k, v in vars(box).items() if k != "home"}), flush=True)
        import os; os._exit(0)
    signal.signal(signal.SIGTERM, finish)
    threading.Thread(target=serve_tcp, args=(box, a.bind), daemon=True).start()
    if a.bluetooth: serve_bluez(box)
    else:
        while True: time.sleep(1)
