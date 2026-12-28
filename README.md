# <img src="assets/icon-512.png" width="40" alt=""> OpenAurga

An open source client for [AURGA Viewer](https://www.aurga.com), the small HDMI and USB device that lets you see and control another computer. It works on your local network, without an AURGA account.

**This is an early beta for Windows, Linux and Android.** It has been used with one device, on firmware 5.0.0.0.

OpenAurga is not made or supported by AURGA.

## What it does

- Shows the picture at 60 frames per second, decoded on the graphics card, with sound
- Finds your AURGA by itself and reconnects if the connection drops
- Sends keyboard and mouse, including the Windows key and Alt+Tab in full screen
- Has a relative mouse mode for games
- Keeps the mouse in line when the computer adds black bars around its desktop
- Pastes text, sends key combinations, wakes computers over the network and measures the delay
- On phones and tablets, controls the computer by touch, with an on-screen keyboard and zooming

## Getting started

You need Windows 10 or 11, Linux on a 64-bit Intel or AMD processor, or Android 8 or newer, and an AURGA Viewer that is already set up on your network. Its first setup, including Wi-Fi, still needs the official app.

1. Download the newest version from the [Releases page](https://github.com/yotoprules/OpenAurga/releases). For Windows, take the installer, `OpenAurga-setup.exe`, or the zip file, which you can unpack anywhere. For Linux, take `OpenAurga-x86_64.AppImage`. For Android, take `OpenAurga.apk`.
2. Run it.
   - Windows may warn about an unknown publisher, because the program isn't signed. Choose **More info**, then **Run anyway**.
   - On Linux, first allow the file to run, in its properties or with `chmod +x OpenAurga-x86_64.AppImage`. If your system can't open AppImages, start it with `--appimage-extract-and-run`.
   - On Android, open the downloaded file and allow your browser or file manager to install apps when it asks.
3. Your AURGA should appear in the list. If it doesn't, choose **Add by address** and type its IP address.
4. Choose **Connect** and type the passcode.

| While connected | |
|---|---|
| Ctrl + right-click | Open the menu, and free the pointer in relative mouse mode |
| Ctrl + Alt + Enter | Full screen on or off |
| Ctrl + Alt + End | Send Ctrl+Alt+Del |

| On Android | |
|---|---|
| Tap, or tap with two fingers | Click, or right-click |
| Move one finger, or two | Move the pointer, or scroll |
| Hold, then move | Drag |
| Pinch | Zoom |
| Tap twice with two fingers | Show or hide the keyboard |
| Tap with three fingers | Open the menu |
| Turn the device on its side, or back | Enter or leave full screen |

The menu also has a direct mode, where the pointer goes where you touch, and two touchscreen modes.

## Good to know

- Remote access through AURGA's servers, account logins, streaming over the USB cable and firmware updates aren't supported. OpenAurga can check for newer firmware, but you install it with the official app.
- Devices with firmware older than version 2 aren't supported.
- "Cut off black bars" can also cut the bars of a full-screen film. Turn it off in the settings or the menu while watching.
- H.265 video, which some devices may send, hasn't been tested.

## Privacy

OpenAurga talks to your AURGA, with two exceptions:

- When it starts, it asks GitHub whether there is a newer version. You can turn this off in the settings. It never downloads or installs anything by itself.
- **Check for new firmware** asks aurga.com for the newest version number, only when you choose it.

If you let it remember a passcode on Windows, Windows encrypts it for your user account. On Linux it is encrypted with a key from your desktop's keyring. **Without a keyring, the passcode is stored unencrypted**, in a file that only your user account can read. On Android it is encrypted with a key from the device's key store.

| | Settings | Log |
|---|---|---|
| Windows | `%APPDATA%\OpenAurga` | `openaurga-log.txt`, beside the program |
| Linux | `~/.config/openaurga` | `~/.local/state/openaurga/openaurga-log.txt` |
| Android | inside the app | **Settings**, **Log file**, **Save** |

The log never holds passcodes, typed text or pictures.

## Reporting a problem

Open an issue and say what you did, what happened, your version of Windows, Linux or Android and your AURGA's firmware version. The log helps a lot. Never post your passcode.

## Building

You need [Rust](https://rustup.rs).

- On Windows: `cargo build --release`
- For the installer, also run `makensis -DVERSION=0.5.1 installer/openaurga.nsi` with [NSIS](https://nsis.sourceforge.io). On Windows, add `-DEXE=` with the path of the program you built
- On Linux, for Windows: install MinGW-w64, run `rustup target add x86_64-pc-windows-gnu`, then `cargo build --release --target x86_64-pc-windows-gnu`
- On Linux, for Linux or Android: see below

The Linux program brings its own SDL and a small part of FFmpeg. On Ubuntu 24.04, install the packages listed in `tools/linux/packages.txt`, then `pip install ziglang` and `cargo install cargo-zigbuild`. After that:

- `tools/linux/build.sh` builds a program that runs on older systems too, and `tools/linux/appimage.sh` packs it into an AppImage
- `cargo build -p openaurga-linux` builds one for your own computer, once `tools/linux/headers.sh` and `tools/linux/ffmpeg.sh` have run

For Android, install JDK 17 or newer and Android's [command line tools](https://developer.android.com/studio#command-line-tools-only), set `ANDROID_HOME`, and install the packages listed in `tools/android/packages.txt` with `sdkmanager`. Add the Rust targets `aarch64-linux-android`, `armv7-linux-androideabi` and `x86_64-linux-android`. Then `tools/android/build.sh` tests the app and builds `target/OpenAurga.apk`. An app you build yourself has another signature, so Android only installs it after you remove the published one.

Run the tests with `cargo test`. Leave out the Linux program with `--workspace --exclude openaurga-linux` if you haven't set up its build. `python tests/run.py target/release/openaurga-probe` also tries the connection against a simulated device, and needs ffmpeg, openssl and pexpect.

| Folder | |
|---|---|
| `crates/openaurga-proto` | the network protocol, with no networking or interface code |
| `crates/openaurga-client` | finds a device, keeps the session going and queues input |
| `crates/openaurga-ui` | device list, settings and help, drawn with egui |
| `crates/openaurga-windows` | the Windows program |
| `crates/openaurga-linux` | the Linux program |
| `crates/openaurga-android` | the Rust part of the Android app |
| `android` | the Android app itself, in Kotlin |
| `crates/openaurga-probe` | command line tool that tests a connection to a real device |
| `docs/protocol.md` | how the device's network protocol works |
| `tests` | a simulated device, and tests that use it |

To release a new version, describe it in `CHANGELOG.md` and raise the version in `Cargo.toml`. Once that reaches the main branch, the Build action publishes it. Other changes don't make a release.

## Licence

[GNU General Public License version 3](LICENSE), with an added term under its section 7(b): anything you build from OpenAurga must credit it. [NOTICE.md](NOTICE.md) has the words to keep.
