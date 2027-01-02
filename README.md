# <img src="assets/icon-512.png" width="40" alt=""> OpenAurga

An open source client for [AURGA Viewer](https://www.aurga.com), the small HDMI and USB device that lets you see and control another computer. It works on your local network, without an AURGA account.

[**Download for Windows, Linux, Android or iOS**](https://github.com/yotoprules/OpenAurga/releases/latest)

![OpenAurga on Windows showing another computer's desktop, with its menu open](docs/images/session.png)

OpenAurga is not made or supported by AURGA. It has been used with one device, on firmware 5.0.0.0.

## What it does

- Shows the picture at up to 60 frames per second, decoded on the graphics card, with sound
- Finds your AURGA by itself and reconnects if the connection drops
- Sends keyboard and mouse, including the Windows key and Alt+Tab in full screen
- Has a relative mouse mode for games
- Keeps the mouse in line when the computer adds black bars around its desktop
- Pastes text, sends key combinations, wakes computers over the network and measures the delay
- Keeps pressing a key such as F2 or Del while a computer starts, to get into its BIOS
- Sets up a new AURGA over Bluetooth, and changes its settings: Wi-Fi network, name, passcode, hotspot and more
- Updates itself, after asking you. On iOS it only tells you about a new version
- Comes in 19 languages
- Installs new firmware on the AURGA (experimental, read the [warning](#good-to-know) first)
- On phones and tablets, controls the computer by touch, with an on-screen keyboard and zooming

## Screenshots

| Your devices | The AURGA's settings |
|---|---|
| ![The device list, with one AURGA online](docs/images/devices.png) | ![Wi-Fi network, name, passcode and hotspot of an AURGA](docs/images/aurga-settings.png) |

| Android: devices | Android: connected, with the keyboard open |
|---|---|
| <img src="docs/images/android-devices.png" width="280" alt="The device list on a phone"> | <img src="docs/images/android-connected.png" width="280" alt="The other computer's picture, a trackpad, a row of keys such as Ctrl and Alt, and the phone's keyboard"> |

The pictures in this section show version 0.6.1 with a simulated AURGA and a made-up desktop.

## Setup guide

You need an AURGA Viewer, and one of these: Windows 10 or 11, Linux on a 64-bit Intel or AMD processor, Android 8 or newer, or an iPhone or iPad with iOS 16 or newer.

### 1. Plug in the AURGA

Connect it to the computer you want to control, with HDMI for the picture and USB for the keyboard and mouse, and make sure it has power.

### 2. Install OpenAurga

Get the file for your system from the [newest release](https://github.com/yotoprules/OpenAurga/releases/latest).

| System | File | How to start it |
|---|---|---|
| Windows | `OpenAurga-setup.exe` | Run it. Windows may warn about an unknown publisher, because the program isn't signed. Choose **More info**, then **Run anyway** |
| Windows, without installing | `OpenAurga-portable.zip` | Unpack it anywhere and run `openaurga.exe` |
| Linux | `OpenAurga-x86_64.AppImage` | Allow the file to run, in its properties or with `chmod +x OpenAurga-x86_64.AppImage`, then open it. If your system can't open AppImages, start it with `--appimage-extract-and-run` |
| Android | `OpenAurga.apk` | Open it, and allow your browser or file manager to install apps when it asks |
| iPhone, iPad | `OpenAurga.ipa` | It isn't in the App Store. Install it with a sideloading tool and your Apple account, see below |

On an iPhone or iPad, use a tool such as [Sideloadly](https://sideloadly.io) or [AltStore](https://altstore.io) on your computer:

1. Connect the device, choose `OpenAurga.ipa` in the tool, and sign in with your Apple account. The tool signs the app for you.
2. On the device, turn on **Settings**, **Privacy & Security**, **Developer Mode**. Then trust your account under **Settings**, **General**, **VPN & Device Management**.
3. When you first open OpenAurga, allow it to use the local network. Without that it can't find your AURGA.

With a free Apple account, the app stops opening after 7 days, until you install it again the same way. Your devices and settings stay.

### 3. Put the AURGA on your Wi-Fi

Skip this if it already is, for example because you set it up with the official app.

1. Choose **Set up by Bluetooth**. The AURGA has to be in the same room.
2. Pick your AURGA. If none appears, unplug it, plug it in again and wait a minute. Close the official app, because only one app can be connected at a time.
3. Choose **Choose a network**, pick your Wi-Fi and type its password.

Without Bluetooth, join the AURGA's own hotspot instead. On Android, **Join its hotspot** helps with that.

### 4. Connect

1. Your device needs to be on the same network as the AURGA, which then appears in the list. If it doesn't, choose **Add by address** and type its IP address. Your router's list of devices shows it.
2. Choose **Connect**. If the AURGA has a passcode, type it.

To set a passcode, or change the name, hotspot or Wi-Fi network later, open the menu beside the device and choose **AURGA settings**.

## Controls

| While connected, on Windows and Linux | |
|---|---|
| Ctrl + right-click | Open the menu, and free the pointer in relative mouse mode |
| Ctrl + Alt + Enter | Full screen on or off |
| Ctrl + Alt + End | Send Ctrl+Alt+Del |

| On Android and iOS | |
|---|---|
| Tap, or tap with two fingers | Click, or right-click |
| Move one finger, or two | Move the pointer, or scroll |
| Hold, then move | Drag |
| Pinch | Zoom |
| Tap twice with two fingers | Show or hide the keyboard |
| Tap with three fingers | Open the menu |
| Move one finger while the keyboard is open | Move the picture, in the direct and touchscreen modes. A tap still goes to the computer |
| Turn the device on its side, or back | Enter or leave full screen |

The menu also has a direct mode, where the pointer goes where you touch, and two touchscreen modes.

## Good to know

- Remote access through AURGA's servers, account logins and streaming over the USB cable aren't supported.
- **Installing firmware can break your AURGA for good.** If the power, the network or the app fails while it installs, the device may never start again, and OpenAurga can't repair it. This copies what the official app does and is experimental. The official app is the safer way.
- Installing firmware, WireGuard and going back to the factory settings have only been tried on a simulated device so far.
- Like the official app, OpenAurga sends Wi-Fi and hotspot passwords to the AURGA unencrypted. Someone who listens in on your network or nearby Bluetooth while you change them could read them.
- Devices with firmware older than version 2 aren't supported.
- "Cut off black bars" can also cut the bars of a full-screen film. Turn it off in the settings or the menu while watching.
- H.265 video, which some devices may send, hasn't been tested.

## Privacy

OpenAurga talks to your AURGA, with two exceptions:

- When it starts, it asks GitHub whether there is a newer version. You can turn this off in the settings. If there is one, it asks you first, and only downloads and installs it from GitHub if you agree.
- **Check for new firmware** asks aurga.com for the newest build number, only when you choose it. If you then choose to install it, it is downloaded from there too.

If you let it remember a passcode on Windows, Windows encrypts it for your user account. On Linux it is encrypted with a key from your desktop's keyring. **Without a keyring, the passcode is stored unencrypted**, in a file that only your user account can read. On Android it is encrypted with a key from the device's key store. On iOS it is kept in the keychain of that device.

| | Settings | Log |
|---|---|---|
| Windows | `%APPDATA%\OpenAurga` | `openaurga-log.txt`, beside the program |
| Linux | `~/.config/openaurga` | `~/.local/state/openaurga/openaurga-log.txt` |
| Android, iOS | inside the app | **Settings**, **Log file**, **Save** |

The log never holds passcodes, typed text or pictures.

## Reporting a problem

Open an issue and say what you did, what happened, your version of Windows, Linux, Android or iOS and your AURGA's firmware version. The log helps a lot. Never post your passcode.

## Building

You need [Rust](https://rustup.rs).

- On Windows: `cargo build --release`
- For the installer, also run `makensis -DVERSION=0.8.0 installer/openaurga.nsi` with [NSIS](https://nsis.sourceforge.io). On Windows, add `-DEXE=` with the path of the program you built
- On Linux, for Windows: install MinGW-w64, run `rustup target add x86_64-pc-windows-gnu`, then `cargo build --release --target x86_64-pc-windows-gnu`. With Rust 1.101 you need binutils 2.44 or newer, or the program crashes on Windows. `python3 tools/check_exe.py` with the path of the program checks for that
- On Linux, for Linux or Android: see below

The Linux program brings its own SDL and a small part of FFmpeg. On Ubuntu 24.04, install the packages listed in `tools/linux/packages.txt`, then `pip install ziglang` and `cargo install cargo-zigbuild`. After that:

- `tools/linux/build.sh` builds a program that runs on older systems too, and `tools/linux/appimage.sh` packs it into an AppImage
- `cargo build -p openaurga-linux` builds one for your own computer, once `tools/linux/headers.sh` and `tools/linux/ffmpeg.sh` have run

For Android, install JDK 17 or newer and Android's [command line tools](https://developer.android.com/studio#command-line-tools-only), set `ANDROID_HOME`, and install the packages listed in `tools/android/packages.txt` with `sdkmanager`. Add the Rust targets `aarch64-linux-android`, `armv7-linux-androideabi` and `x86_64-linux-android`. Then `tools/android/build.sh` tests the app and builds `target/OpenAurga.apk`. An app you build yourself has another signature, so Android only installs it after you remove the published one.

For iOS, you need a Mac with Xcode 16 or newer, [XcodeGen](https://github.com/yonaskolb/XcodeGen) and the Rust targets `aarch64-apple-ios` and `aarch64-apple-ios-sim`, or `x86_64-apple-ios` on a Mac with an Intel processor. `tools/ios/build.sh` builds `target/OpenAurga.ipa`, without a signature for a device. `tools/ios/build.sh test` first tries the app in a simulator with a simulated AURGA, which also needs ffmpeg and OpenSSL.

Run the tests with `cargo test`. Leave out the Linux program with `--workspace --exclude openaurga-linux` if you haven't set up its build. `python tests/run.py target/release/openaurga-probe` also tries the connection against a simulated device, and needs ffmpeg, openssl and pexpect. `tests/settings.sh` does the same for the AURGA's settings and Bluetooth, on Linux.

| Folder | |
|---|---|
| `crates/openaurga-proto` | the network protocol, with no networking or interface code |
| `crates/openaurga-client` | finds a device, keeps the session going and queues input |
| `crates/openaurga-bluetooth` | finds a device over Bluetooth and talks to it, on Windows and Linux |
| `crates/openaurga-ui` | device list, settings and help, drawn with egui |
| `crates/openaurga-windows` | the Windows program |
| `crates/openaurga-linux` | the Linux program |
| `crates/openaurga-android` | the Rust part of the Android app |
| `crates/openaurga-ios` | the Rust part of the iOS app |
| `crates/openaurga-mobile` | what the Android and iOS apps share |
| `android` | the Android app itself, in Kotlin |
| `ios` | the iOS app itself, in Swift |
| `crates/openaurga-probe` | command line tool that tests a connection to a real device |
| `docs/protocol.md` | how the device's network protocol works |
| `tests` | a simulated device, and tests that use it |

To release a new version, describe it in `CHANGELOG.md` and raise the version in `Cargo.toml`. Once that reaches the main branch, the Build action publishes it. Other changes don't make a release.

## Licence

[GNU General Public License version 3](LICENSE), with an added term under its section 7(b): anything you build from OpenAurga must credit it. [NOTICE.md](NOTICE.md) has the words to keep.
