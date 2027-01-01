# AURGA Viewer local network protocol

This was worked out by studying the official clients and a real device, so that other programs can work with it. It is not documentation from AURGA. Discovery, passcode login, commands, video, sound, input and refresh were confirmed on a real device with firmware 5.0.0.0. Items marked (unsure) are still open.

It covers the local network. Cloud accounts, remote access and streaming over USB are left out.

All multi-byte integers are little-endian unless noted.

## Overview

| Purpose | Transport | Device port |
|---|---|---|
| Discovery | UDP | 32469 |
| Session: video, audio, input, control | UDP | 36459 |
| Legacy session, device version below 2 | TCP | 6851 |

The client uses one UDP socket for everything. The official clients bind local port 36549 and pick a random port if that is taken.

A session on current firmware:

1. Discover the device, or start from a known IP address.
2. Send a handshake with the passcode (type 4).
3. The device replies with a status and, on success, the audio format and H.264/H.265 parameter sets.
4. Send session ready (type 5) and wait for its acknowledgement.
5. Send the wake, audio, input and refresh commands (type 8).
6. Receive video and audio, acknowledge video blocks, and send input.

## Discovery

The official client sends one UDP datagram to every address from .1 to .254 of each local /24, port 32469, pausing 10 ms after every fifth address. It does not use broadcast or multicast. The body is ASCII:

    mdc[<local UDP port>]=<Unix time in ms>|0

The reply comes from port 32469 and is ASCII `key="value"` pairs separated by whitespace:

| Key | Meaning |
|---|---|
| `mds` | device name |
| `id` | device id |
| `host` | device software or maker name |
| `model` | model |
| `ip` | device address |
| `apip` | address on the device's own hotspot (unsure) |
| `build` | firmware build number, decimal; 12 digits on the tested device, so it needs 64 bits |
| `flags` | hexadecimal bit field |
| `version` | `a.b.c.d`; the first number selects the protocol |
| `secured` | 1 on the tested device, even without a passcode, so try to log in without one first |
| `bridged` | unknown |
| `hid_speed` | input device speed mode |
| `account` | 16-byte account id as hex, if bound to an account |

If the first number of `version` is 2 or more, use the UDP session below. Otherwise the official client uses TCP.

## Packet header, 16 bytes

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | ASCII `RHVA` |
| 4 | 1 | version, sent as 3 |
| 5 | 1 | type; bit 7 set means every payload byte is inverted |
| 6 | 2 | `total`, meaning depends on type |
| 8 | 2 | `packetId`, meaning depends on type |
| 10 | 4 | `no`, sequence number |
| 14 | 2 | payload size |
| 16 | | payload |

One datagram can hold several packets back to back.

| Type | Direction | Meaning |
|---|---|---|
| 1 | from device | audio |
| 2 | both | video block; from client, video acknowledgement |
| 3 | both | input; from device, acknowledgement of input `no` |
| 4 | both | handshake |
| 5 | both | session ready |
| 6 | from device | latency report; echo the header with size 0 |
| 8 | both | command; from device, acknowledgement |
| 20 | from device | HDMI signal changed; echo the header with size 0 |
| 21 | from device | audio format changed; echo the header with size 0 |
| 22 | from device | video parity block |
| 30 | both | address probe, used for cloud connections |

## Reliable packets (types 4, 5 and 8)

These share one counter for `no`. The official client starts it at a random value from 0 to 9999, increments it for each packet, sends one at a time, and repeats the current one every 500 ms until the device replies with the same type and `no`. After 4 seconds it drops the packet. If that packet was a handshake, it closes the session.

## Handshake

Type 4, payload 49 bytes:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | 0 = no passcode, 1 = passcode, 2 or 3 = account |
| 1 | 16 | random nonce |
| 17 | 16 | passcode, zero-padded to 16 bytes, then encrypted |
| 33 | 16 | account use only, otherwise 0 |

### Passcode encryption

AES-128 in CTR mode with a 128-bit big-endian counter.

- Initial counter: `a2b400aea391e64003f0d4eea29d765b`
- Key: the nonce with bytes 2 and 11 swapped, bytes 5 and 6 swapped, and byte 9 inverted (counting from 0).

Test vectors:

| Passcode | Nonce | Encrypted |
|---|---|---|
| `passw0rd` | `cd072cd8be6f9f62ac4c09c28206e7e3` | `131a6dae90d6c179aab187ad137c0957` |
| `1234` | `f5b165224a58b791df6af1d8303e61cd` | `77447603a272093a216ab5a4ec97f257` |

### Reply

Type 4, payload offsets:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type |
| 1 | 1 | status: 0 = accepted, 1 or 2 = passcode missing or wrong, 3 = account needed |
| 2 | 1 | audio enabled |
| 3 | 1 | audio channels |
| 4 | 2 | audio sample rate |
| 6 | 1 | video present |
| 7 | 1 | size of parameter sets |
| 8 | | parameter sets |
| 58 | 1 | 1 = H.265, otherwise H.264; valid when the header version is 3 or more |

After status 0, send type 5 with an empty payload.

## Commands

Type 8, payload 65 bytes, zero-filled: a command byte, then its arguments.

| Command | Meaning | Arguments |
|---|---|---|
| 0 | video on or off | 1 byte |
| 1 | audio on or off | 1 byte |
| 2 | input on or off | 1 byte |
| 3 | video quality | 1 byte, 0 to 3. Android calls these basic to ultra high; Windows calls them Internet, Streaming, HD and Game. The device then starts its stream anew, see type 20 |
| 4 | frame rate | 1 byte; the legacy client offers 0 (automatic), 30 and 60 |
| 5 | refresh | none; asks for a fresh picture (gives a keyframe) |
| 6 | resolution | width, height, screen width, screen height, 2 bytes each |
| 7 | wake | none |
| 8 | reboot the device | none |
| 9 | paste text | 2-byte length, then ASCII text up to 4096 bytes; payload is length + 3 |

Restart and paste were only tried on a simulated device by the author of this document. The official client only offers paste to devices with a major version above 2.

After the type 5 acknowledgement the official client sends 7, 1, 2, then 5.

### Wake on LAN

A single 61-byte datagram to the session port, with its own format and no reply. It works without a session. The Windows client only offers it when bit 2 (value 4) of `flags` in the discovery reply is set. `wake.rs` has test vectors.

    4 bytes   RHVA
    1 byte    2
    1 byte    0x6e
    8 bytes   zero
    2 bytes   45, the size of the rest
    16 bytes  random nonce
    16 bytes  key: MD5 of the device id (8 bytes) followed by the nonce, scrambled in its own way (see `wake.rs` in the source)
    13 bytes  AES-128-CTR with that key and the passcode's counter: 0 for the computer set up in the device or 1 for the address given, MAC address (6), six zero bytes


## Video

Type 2 from the device:

- `no`: frame number
- `total`: number of blocks in the low 15 bits. Bit 15 means the last 16 bytes of the last block's payload are an MD5 of the frame. The payload size includes them, so remove them before decoding.
- `packetId`: block index. Block *n* starts at byte *n* x 1200 of the frame.

A completed frame is Annex B H.264 or H.265.

### Acknowledgement

Copy the received header and change these fields: `total` = number of units waiting in the client's decoder queue, size = 4. The payload is a 32-bit bitmap of the blocks received in the same group of 32, where the group is `packetId / 32`.

The official client sends one when the group has no gaps so far, or when half the reported round trip has passed since the last one for that group (minimum 2 ms). Repeated acknowledgements alternate between plain and inverted payloads. The decoder queue figure probably lets the device slow down when the client falls behind (unsure).

### Parity, type 22

`no` is the frame and `total` the block count. Payload: group start (2), group count (2), parity size (2), frame size (4), then the XOR of every block in the group. The official client only uses it when exactly one block of the frame is missing.

### Latency report, type 6

Payload is four 32-bit values: capture, encoder, encoder to network, network. The client treats the last as microseconds.

### HDMI change, type 20

`packetId` 1 means a signal is present and the payload holds new parameter sets. Anything else means no signal. The device also sends this after a new video quality, with the same parameter sets as before. A decoder can go on with the next keyframe then.

## Audio

Type 1 carries raw 16-bit PCM. The channel count and sample rate come from the handshake reply or from type 21, whose payload is channels (4) then sample rate (4). Zero channels means stop. Packets with an old `no` are ignored, and nothing is resent.

## Input

Type 3, `packetId` 0, with its own `no` counter. The payload is one or more records, under 1 KB in total:

    2 bytes  record length including this header (report + 3)
    1 byte   8
    n bytes  report

The client keeps only one input packet in flight. It repeats it about every 20 ms until the device sends back type 3 with the same `no`, and queues new input meanwhile. Every second repeat is inverted.

| Report | Bytes |
|---|---|
| Keyboard state | `1`, modifiers, `0`, six USB HID key codes |
| Relative mouse | `2`, buttons, dx, dy, wheel |
| Absolute mouse | `4`, buttons, x (2), y (2), wheel |
| Soft key press | `10`, modifiers, `0`, six USB HID key codes |

Mouse buttons: 1 = left, 2 = right, 4 = middle. Absolute x and y run from 0 to 32767 across the picture. Movements and wheel are signed bytes. Modifiers are the standard USB HID bits. Touch and stylus reports exist but are not documented here.

`hid_speed` 0 in the discovery reply is USB 1.1, which AURGA recommends for mouse and pen. 1 is USB 2.0, meant for multi-touch.

## Device settings

Taken from the official clients. Reading and saving the settings, looking for networks and the USB mode were confirmed over the network on a real device with firmware 5.0.0.0, build 261116115828. The rest was only tried on a simulated device. `manage.rs` has test vectors.

Commands are lines of text. Over the network, each one goes over its own TCP connection to port 32465, and the device answers with a line and closes it. An answer is a list of `name="value"` like the one in discovery. `rc` is 0 for success and 2 for a wrong passcode.

Every command carries `key`, the hexadecimal of a 16-byte nonce followed by the passcode encrypted as above (AES-128-CTR, same counter), without padding. The nonce becomes the key like this, counting from 0:

| For | Swapped | Inverted |
|---|---|---|
| the passcode in a command | 0 and 4, 7 and 9 | 11 |
| the passcode in the answer to `get device_info` | 0 and 4, 7 and 9 | 6 |
| the new passcode in `set device_info` | 7 and 10, 2 and 5 | 3 |

Names, passwords and the WireGuard configuration are the hexadecimal of their UTF-8 text. They aren't encrypted.

| Command | Values |
|---|---|
| `get device_info` | answers with `id`, `key`, `name`, `ssid`, `bssid`, `ip`, `apip`, `channel`, `country`, `network_password`, `version`, `build`, `hid_speed`, `wol_mac`, `wol_port`, `auto_disable_hotspot`, `wireguard` |
| `set device_info` | `name`, `auto_disable_hotspot`, `device_passcode`, `network_password` (of the hotspot), `country`, `channel`, `wol_mac`, `wol_port`, always all of them. It restarts itself after a new name, hotspot password or country |
| `scan_network` | then, some seconds later, `get wlan_ap_list`, which repeats `ssid`, `bssid`, `secured`, `signal`, `channel` |
| `set access_point` | `ssid`, `bssid` (zeros for any), `password`, `static`, `ip`, `mask`, `gateway`, `dns` |
| `remove_access_point` | `bssid`, `ssid` |
| `set hid_speed` | `speed`, 0 for USB 1.1 and 1 for USB 2.0. It restarts itself |
| `set wireguard` | `config`, empty to turn it off |
| `reboot`, `factory_reset`, `update_firmware` | none |

### Bluetooth

The device broadcasts manufacturer data with company number 0x5351 and 23 bytes: 2 unknown, id (8), IP address (4), address on its hotspot (4), 5 unknown. The same commands go to the characteristic whose UUID begins `00009ab0`, and answers come as notifications from it.

Both are cut into pieces of up to 19 bytes. A byte ahead of each holds its length, plus 0x40 for the first piece and 0x80 for the last. An answer begins with 4 more bytes, of which the first is 15.

### Firmware

`https://www.aurga.com/fw/latest.txt` holds the newest build number and the MD5 of the image, separated by `|`. The image is `https://aurga.com/fw/latest.img`.

After `update_firmware` the device listens on TCP port 13579 for a moment. It takes the size (4 bytes, little-endian), the MD5 (16 bytes) and then the image. The official client sends 64 KB at a time with pauses of 20 ms, and then has the user wait 80 seconds. The device doesn't report whether it worked. A mistake here can leave a device that no longer starts.

## Notes from a real device

Firmware 5.0.0.0 with a 1920 x 1080 signal, over the local network.

- **Frame rate:** 60 fps on the device's own setting, so command 4 isn't needed for it. The gap between frames had a median of 16.7 ms and a maximum of 22.3 ms. The stream was H.264 at about 4 Mbit/s.
- **Keyframes don't come on a schedule.** After losing a frame, send refresh, or the picture stays damaged.
- **The MD5 trailer** wasn't used.
- **Frame reordering isn't limited in the stream**, so a decoder may hold back several frames. Adding `max_num_reorder_frames` = 0 to the parameter sets before decoding avoids that.
- **The stream can stop after a restart.** Two or three seconds after the first login following a restart, the device sometimes stops sending video, sound and latency reports, but still answers commands, input and logins. Why isn't known. Logging in again from the same local port is accepted and changes nothing. After a login from another port, the stream began about 4 seconds after the last packet from the old one, so the device seems to serve one port at a time and to give up on it after 4 seconds of silence.
- **Mouse reports must be paced.** The device confirms each one in about 2 ms but passes them on more slowly and queues the rest. Sending about 500 a second makes the pointer lag further and further behind. One every 12 ms works well.
- **Mouse positions cover the desktop, not the picture.** The device sends the whole HDMI signal. If the computer adds black bars around its desktop, measure positions from the edges of the desktop inside them.
- **Complex scenes drop frames.** At quality 2 the stream levels off near 5.5 Mbit/s, and the device leaves out up to 15% of the frames. Their numbers have no gaps, so only the frame rate shows it.
- **Not tried yet:** H.265, and whether command 4 can lower the frame rate.
