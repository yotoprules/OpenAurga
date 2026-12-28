# <img src="assets/icon-512.png" width="40" alt=""> OpenAurga

An open source client for [AURGA Viewer](https://www.aurga.com), the small HDMI and USB device that lets you see and control another computer. It works on your local network, without an AURGA account.

**This is an early beta for Windows.** It has been used with one device, on firmware 5.0.0.0. Linux and Android versions are planned.

OpenAurga is not made or supported by AURGA.

## What it does

- Shows the picture at 60 frames per second, decoded on the graphics card, with sound
- Finds your AURGA by itself and reconnects if the connection drops
- Sends keyboard and mouse, including the Windows key and Alt+Tab in full screen
- Has a relative mouse mode for games
- Keeps the mouse in line when the computer adds black bars around its desktop
- Pastes text, sends key combinations, wakes computers over the network and measures the delay

## Getting started

You need Windows 10 or 11 and an AURGA Viewer that is already set up on your network. Its first setup, including Wi-Fi, still needs the official app.

1. Download the newest version from the [Releases page](https://github.com/yotoprules/OpenAurga/releases). Take the installer, `OpenAurga-setup.exe`, or the zip file, which you can unpack anywhere.
2. Run it. Windows may warn about an unknown publisher, because the program isn't signed. Choose **More info**, then **Run anyway**.
3. Your AURGA should appear in the list. If it doesn't, choose **Add by address** and type its IP address.
4. Choose **Connect** and type the passcode.

| While connected | |
|---|---|
| Ctrl + right-click | Open the menu, and free the pointer in relative mouse mode |
| Ctrl + Alt + Enter | Full screen on or off |
| Ctrl + Alt + End | Send Ctrl+Alt+Del |

## Good to know

- Remote access through AURGA's servers, account logins, streaming over the USB cable and firmware updates aren't supported. OpenAurga can check for newer firmware, but you install it with the official app.
- Devices with firmware older than version 2 aren't supported.
- "Cut off black bars" can also cut the bars of a full-screen film. Turn it off in the settings or the menu while watching.
- H.265 video, which some devices may send, hasn't been tested.

## Privacy

OpenAurga talks to your AURGA, with two exceptions:

- When it starts, it asks GitHub whether there is a newer version. You can turn this off in the settings. It never downloads or installs anything by itself.
- **Check for new firmware** asks aurga.com for the newest version number, only when you choose it.

If you let it remember a passcode, Windows encrypts it for your user account. Settings are in `%APPDATA%\OpenAurga`. The log, `openaurga-log.txt`, is beside the program and never holds passcodes, typed text or pictures.

## Reporting a problem

Open an issue and say what you did, what happened, your Windows version and your AURGA's firmware version. The log helps a lot. Never post your passcode.

## Building

You need [Rust](https://rustup.rs).

- On Windows: `cargo build --release`
- For the installer, also run `makensis -DVERSION=0.3.1 installer/openaurga.nsi` with [NSIS](https://nsis.sourceforge.io). On Windows, add `-DEXE=` with the path of the program you built
- On Linux, for Windows: install MinGW-w64, run `rustup target add x86_64-pc-windows-gnu`, then `cargo build --release --target x86_64-pc-windows-gnu`

Run the tests with `cargo test`. `python tests/run.py target/release/openaurga-probe` also tries the connection against a simulated device, and needs ffmpeg, openssl and pexpect.

| Folder | |
|---|---|
| `crates/openaurga-proto` | the network protocol, with no networking or interface code |
| `crates/openaurga-client` | finds a device, keeps the session going and queues input |
| `crates/openaurga-ui` | device list, settings and help, drawn with egui |
| `crates/openaurga-windows` | the Windows program |
| `crates/openaurga-probe` | command line tool that tests a connection to a real device |
| `docs/protocol.md` | how the device's network protocol works |
| `tests` | a simulated device, and tests that use it |

To make a release, raise the version in `Cargo.toml`, describe it in `CHANGELOG.md`, then run the Build action by hand with "Also make a draft release" ticked. Look the draft over on the Releases page and publish it.

## Licence

[GNU General Public License version 3](LICENSE), with an added term under its section 7(b): anything you build from OpenAurga must credit it. [NOTICE.md](NOTICE.md) has the words to keep.
