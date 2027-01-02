# Changes

## 0.8.0

- **OpenAurga for iPhone and iPad.** It has what the Android app has: touch control, the on-screen keyboard, full screen when you turn the device, sound, Bluetooth setup and the AURGA's settings. It needs iOS 16 or newer and isn't in the App Store, so you install it with a sideloading tool and your own Apple account. The setup guide in the README says how. It tells you about new versions, but can't install them itself

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, `OpenAurga-x86_64.AppImage` for Linux, `OpenAurga.apk` for Android, or `OpenAurga.ipa` for iPhone and iPad. Version 0.7.0 and newer update themselves.

## 0.7.2

- **No more frozen picture after the AURGA restarts.** OpenAurga now gives the AURGA 5 seconds to settle before it reconnects. Video that starts sooner stopped after 2 or 3 seconds

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, `OpenAurga-x86_64.AppImage` for Linux, or `OpenAurga.apk` for Android. Version 0.7.0 and newer update themselves.

## 0.7.1

- **The picture comes back after the AURGA restarts.** It could freeze a second or two after the connection returned, at 0 fps, while the mouse and keyboard still worked. The AURGA sometimes stops sending then. OpenAurga now notices and connects in a way that makes it start again, so the picture returns by itself after some seconds, instead of only after you disconnect

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, `OpenAurga-x86_64.AppImage` for Linux, or `OpenAurga.apk` for Android. Version 0.7.0 updates itself.

## 0.7.0

- **OpenAurga updates itself.** When it starts and finds a newer version, it asks whether to update, then downloads it, installs it and starts again. On Android, the system asks once more before it installs anything. You can put it off, skip a version, or turn the check off in the settings
- **On Windows, the program starts again.** The earlier downloads for Windows crashed at once on most computers, because of a fault in the tools they were built with. If you have one of them, install this version over it. Your settings stay
- **19 languages.** The programs and the installer now also come in Arabic, Chinese (simplified and traditional), Dutch, French, German, Hindi, Indonesian, Italian, Japanese, Korean, Polish, Portuguese, Russian, Spanish, Turkish, Ukrainian and Vietnamese. They follow your system's language, or the one you choose under **Language** in the settings. Claude made the translations and no native speaker has checked them yet, so corrections are welcome

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, `OpenAurga-x86_64.AppImage` for Linux, or `OpenAurga.apk` for Android. Version 0.6.1 and older can't update themselves yet, so install this one by hand.

## 0.6.1

You no longer need the official app to set up an AURGA.

- **Set up by Bluetooth** finds an AURGA nearby, also a new one or one that isn't on your Wi-Fi, and connects it to a network
- **AURGA settings**, in the menu beside a device, changes its Wi-Fi network, name, passcode, hotspot, Wake on LAN, USB mode and WireGuard, restarts it, or goes back to its factory settings
- **Check for new firmware** can now install it. This is experimental and can break your AURGA for good if something goes wrong, so read the warning first. The official app is the safer way
- **Keep pressing** in the menu presses a key such as F2 or Del over and over, to get into the BIOS of a computer that starts
- The firmware is shown as its build number
- On Android: while the keyboard is open in the direct and touchscreen modes, one finger moves the picture, so you can see what you type. A tap still goes to the computer
- On Android 10 or newer, the app can join the AURGA's own hotspot by itself
- An AURGA without a passcode no longer makes the Windows and Linux programs ask for one

Installing firmware, WireGuard and going back to the factory settings have only been tried on a simulated AURGA so far.

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, `OpenAurga-x86_64.AppImage` for Linux, or `OpenAurga.apk` for Android.

## 0.5.1

OpenAurga now also runs on Android phones and tablets, from Android 8.

- Turn the device on its side for full screen, and back to leave it. Upright, there is a trackpad below the picture
- Tap to click, tap with two fingers to right-click, move two fingers to scroll, hold and move to drag, pinch to zoom
- Tap with three fingers for the menu, and twice with two fingers for the keyboard, which has a row of keys such as Ctrl, Esc and F1 to F12
- Other touch modes: the pointer goes where you touch, or the AURGA passes your fingers on as a touchscreen
- Works with a mouse, a pen or a keyboard connected to the device
- Layouts for phones, tablets and split screen, in a light and a dark theme

On all systems, the app now also reconnects when the AURGA still answers but has stopped sending the picture.

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, `OpenAurga-x86_64.AppImage` for Linux, or `OpenAurga.apk` for Android. On Android, open the file and allow your browser or file manager to install apps when it asks.

## 0.4.1

OpenAurga now also runs on Linux.

- One file for all distributions with glibc 2.28 or newer, such as Ubuntu 20.04, Debian 11 and anything newer, on 64-bit Intel and AMD processors
- The same features and look as on Windows
- Works on Wayland and X11. In full screen, the Windows key and Alt+Tab go to the connected computer
- Decodes video on Intel, AMD and NVIDIA graphics cards, or on the processor. Decoding on a graphics card is untested on Linux so far

Nothing changes on Windows.

**Download** `OpenAurga-setup.exe` or `OpenAurga-portable.zip` for Windows, or `OpenAurga-x86_64.AppImage` for Linux. On Linux, allow the file to run in its properties, or with `chmod +x`, and open it.

## 0.3.1

The first beta, for Windows 10 and 11.

- Live picture at 60 frames per second and sound, decoded on the graphics card
- Finds your AURGA on the local network and reconnects by itself
- Keyboard and mouse, with a relative mouse mode for games
- Ctrl + right-click menu with full screen, send keys, paste text, picture options, network bandwidth, Wake on LAN and more
- Keeps the mouse in line when the computer adds black bars around its desktop
- Tells you when a newer version is available

**Download** `OpenAurga-setup.exe` to install it, or `OpenAurga-portable.zip` to run it without installing. Windows may warn about an unknown publisher, because the program isn't signed. Choose **More info**, then **Run anyway**.

**Good to know**

- It has been used with one device, on firmware 5.0.0.0. H.265 video hasn't been tested.
- It works on the local network only. Setting up a new AURGA and updating its firmware still need the official app.
- "Cut off black bars" can also cut the bars of a full-screen film. You can turn it off in the menu.

OpenAurga is not made or supported by AURGA.
