import SwiftUI

/// The pages outside of a connection.
struct HomeView: View {
    @ObservedObject var model: AppModel
    @ObservedObject var store: Store

    var body: some View {
        TabView(selection: $model.tab) {
            NavigationStack(path: $model.path) {
                DevicesPage(model: model, store: store).navigationDestination(for: AppModel.Page.self) {
                    switch $0 {
                    case .bluetooth: BluetoothPage(model: model, bluetooth: model.bluetooth)
                    case .settings(let m): DeviceSettingsPage(model: model, m: m)
                    }
                }
            }
            .tabItem { Label(t("Devices"), systemImage: "display") }.tag(AppModel.Tab.devices)
            NavigationStack { SettingsPage(model: model, store: store) }
                .tabItem { Label(t("Settings"), systemImage: "gearshape") }.tag(AppModel.Tab.settings)
            NavigationStack { HelpPage(model: model) }
                .tabItem { Label(t("Help"), systemImage: "questionmark.circle") }.tag(AppModel.Tab.help)
        }
        .tint(.accent)
        .id(Words.code)
        .overlay { if let d = model.connecting { connecting(d) } }
        .overlay { if let i = model.installing { installing(i.kind, i.percent) } }
        .overlay(alignment: .bottom) { if let said = model.said { Saying(text: said).padding(.bottom, 70) } }
        .animation(.easeOut(duration: 0.2), value: model.said)
        .sheet(item: $model.sheet) { SheetView(model: model, store: store, sheet: $0).environment(\.layoutDirection, direction) }
        .environment(\.layoutDirection, direction)
    }

    private var direction: LayoutDirection { Words.mirrored ? .rightToLeft : .leftToRight }

    /// A box above everything else, which can't be used meanwhile.
    private func box<V: View>(@ViewBuilder _ content: () -> V) -> some View {
        ZStack {
            Color.black.opacity(0.4).ignoresSafeArea()
            VStack(spacing: 14) { content() }
                .multilineTextAlignment(.center)
                .padding(24)
                .frame(maxWidth: 340)
                .background(Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 18))
                .padding(24)
        }
        .accessibilityAddTraits(.isModal)
    }

    private func connecting(_ d: Device) -> some View {
        box {
            ProgressView()
            Text(t("Connecting to {name}", ["name": d.title])).font(.headline)
            Text(model.onNetwork ? t("This usually takes a second.") : t("This device isn't on Wi-Fi. The AURGA has to be on the same network.")).font(.subheadline).foregroundStyle(.secondary)
            Button(t("Cancel")) { model.giveUp() }.buttonStyle(.bordered)
        }
    }

    private func installing(_ kind: Int, _ percent: Int) -> some View {
        box {
            Text(t("Installing firmware")).font(.headline)
            Text(kind == 0 ? t("Downloading it from aurga.com") : kind == 1 ? t("Sending it to your AURGA") : percent < 100 ? t("Your AURGA is installing it") : t("Waiting for your AURGA to come back"))
            ProgressView(value: Double(percent), total: 100)
            Text(t("Keep the AURGA plugged in, and keep this app open.")).font(.subheadline).foregroundStyle(Color.bad)
        }
    }
}

struct Saying: View {
    let text: String

    var body: some View {
        Text(text).font(.subheadline).foregroundStyle(.white).multilineTextAlignment(.center)
            .padding(.horizontal, 16).padding(.vertical, 10)
            .background(.black.opacity(0.85), in: RoundedRectangle(cornerRadius: 12))
            .padding(.horizontal, 20)
            .allowsHitTesting(false)
    }
}

/// Small text below the name of something.
struct Quiet: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(.footnote).foregroundStyle(.secondary) }
}

/// A name, with a line about it.
struct Named: View {
    let title: String
    let about: String
    init(_ title: String, _ about: String = "") { (self.title, self.about) = (title, about) }

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title)
            if !about.isEmpty { Quiet(about) }
        }
    }
}

/// One of several choices, with a line about each.
struct Choice<T: Hashable>: View {
    let all: [(T, String, String)]
    let chosen: T
    let choose: (T) -> Void

    var body: some View {
        ForEach(all, id: \.0) { value, title, about in
            Button { choose(value) } label: {
                HStack {
                    Named(title, about).foregroundStyle(Color.primary)
                    Spacer()
                    if value == chosen { Image(systemName: "checkmark").foregroundStyle(Color.accent).fontWeight(.semibold) }
                }
                .contentShape(Rectangle())
            }
            .accessibilityAddTraits(value == chosen ? .isSelected : [])
        }
    }
}

struct DevicesPage: View {
    @ObservedObject var model: AppModel
    @ObservedObject var store: Store

    var body: some View {
        List {
            if model.searched && !model.onNetwork && !store.devices.contains(where: \.online) {
                Section { Named(t("This device isn't on Wi-Fi"), t("OpenAurga works on your local network. Join the Wi-Fi that your AURGA is on.")) }
            }
            if store.devices.isEmpty { Section { nothing } }
            ForEach(store.devices, id: \.row) { d in Section { DeviceRow(model: model, store: store, d: d) } }
            if model.searched && model.onNetwork && !store.devices.contains(where: \.online) {
                Section {
                    Quiet(t("If your AURGA is on this network, check that OpenAurga may use the local network. The switch is in the system's settings for this app."))
                    Button(t("Open settings")) { model.openSettings() }
                }
            }
            Section(t("New AURGA, or not on this Wi-Fi")) {
                Button(t("Set up by Bluetooth")) {
                    model.path.append(.bluetooth)
                    model.bluetooth.search()
                }
                Button(t("Join its hotspot")) {
                    model.message(t("Join the AURGA's hotspot"), t("Open the system's Wi-Fi settings and choose the network that has the same name as the AURGA. Then come back to this app."))
                }
            }
        }
        .navigationTitle(t("Devices"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) { Button(t("Add by address"), systemImage: "plus") { model.sheet = .address } }
            ToolbarItem(placement: .cancellationAction) { if !model.searched { ProgressView().accessibilityLabel(t("Searching")) } }
        }
        .refreshable {
            model.search()
            try? await Task.sleep(nanoseconds: 1_500_000_000)
        }
    }

    private var nothing: some View {
        VStack(spacing: 10) {
            Image(systemName: "display").font(.system(size: 40)).foregroundStyle(.secondary).accessibilityHidden(true)
            Text(model.searched ? t("No AURGA found") : t("Looking for your AURGA")).font(.headline)
            Text(t("Check that it has power and is on your network. If it's new, or not on your Wi-Fi yet, set it up by Bluetooth.")).font(.subheadline).foregroundStyle(.secondary)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .padding(.vertical, 24)
    }
}

struct DeviceRow: View {
    @ObservedObject var model: AppModel
    @ObservedObject var store: Store
    let d: Device

    private var state: (String, Color) {
        d.online ? (t("Online"), .good) : model.searched ? (t("Not answering"), .secondary) : (t("Looking for it"), .secondary)
    }

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: "display").font(.title3).foregroundStyle(Color.accent)
                .frame(width: 46, height: 46).background(Color.accent.opacity(0.14), in: RoundedRectangle(cornerRadius: 11)).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(d.title).font(.headline).lineLimit(1)
                Quiet(d.ip + (d.answer["build"].map { "   " + t("Firmware {build}", ["build": $0]) } ?? "")).lineLimit(1)
                Text("● \(state.0)").font(.footnote).foregroundStyle(state.1).accessibilityLabel(state.0)
            }
            Spacer()
            Menu { items } label: { Image(systemName: "ellipsis.circle").font(.title3).frame(width: 44, height: 44) }
                .accessibilityLabel(t("More for {name}", ["name": d.title]))
        }
        Button { model.connect(d) } label: { Text(t("Connect")).fontWeight(.semibold).frame(maxWidth: .infinity) }
            .buttonStyle(.borderedProminent).tint(.fill).controlSize(.large)
            .listRowSeparator(.hidden, edges: .top)
    }

    @ViewBuilder private var items: some View {
        if d.online { Button(t("AURGA settings"), systemImage: "slider.horizontal.3") { model.open(d) } }
        Button(t("Rename"), systemImage: "pencil") { model.sheet = .rename(d) }
        if d.online {
            Button(t("Wake a computer"), systemImage: "power") { model.sheet = .wake(d) }
            Button(t("Check for new firmware"), systemImage: "arrow.down.circle") { model.sheet = .firmware(d, passcode: d.passcode) }
        }
        if d.passcode != nil {
            Button(t("Forget passcode"), systemImage: "key") {
                d.passcode = nil
                store.save()
                model.say(t("Passcode forgotten."))
            }
        }
        Button(t("Remove from the list"), systemImage: "trash", role: .destructive) {
            model.sure(t("Remove {name}?", ["name": d.title]), t("Its name and passcode are forgotten. It appears again when a search finds it."), t("Remove"), destructive: true) { store.remove(d) }
        }
    }
}

/// How touching works, for the settings and the menu.
enum TouchNames {
    static var all: [(Touch, String, String)] {
        [
            (.trackpad, t("Trackpad"), t("Move the pointer from anywhere. Tap to click.")),
            (.direct, t("Direct"), t("The pointer goes where you touch.")),
            (.windows, t("Touchscreen for Windows"), t("For touch gestures. The AURGA may need to be set to USB 2.0.")),
            (.other, t("Touchscreen for Linux and Android"), t("One finger at a time.")),
        ]
    }
}

/// How far the pointer moves.
struct SpeedSlider: View {
    @ObservedObject var store: Store

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text(t("Pointer speed"))
                Spacer()
                Text("\(Int(store.speed))%").foregroundStyle(.secondary).monospacedDigit()
            }
            Slider(value: $store.speed, in: 50...300, step: 10).accessibilityLabel(t("Pointer speed"))
        }
    }
}

struct SettingsPage: View {
    @ObservedObject var model: AppModel
    @ObservedObject var store: Store

    var body: some View {
        Form {
            Section {
                Picker(t("Language"), selection: $store.language) {
                    Text(t("Same as the system")).tag("")
                    ForEach(Core.languages(), id: \.0) { code, name in Text(name).tag(code) }
                }
                .onChange(of: store.language) { _ in model.useLanguage() }
                Picker(t("Theme"), selection: $store.theme) {
                    Text(t("Same as the system")).tag(Theme.system)
                    Text(t("Light")).tag(Theme.light)
                    Text(t("Dark")).tag(Theme.dark)
                }
                .onChange(of: store.theme) { _ in model.root?.useLook() }
            }
            Section(t("When connecting")) {
                Toggle(isOn: $store.sound) { Named(t("Play sound"), t("Turning it off also saves bandwidth.")) }
                Toggle(isOn: $store.input) { Named(t("Send touch and keyboard"), t("Turn it off to only watch.")) }
            }
            Section(t("Touch")) {
                Choice(all: TouchNames.all, chosen: store.touch) { store.touch = $0 }
                Toggle(isOn: $store.relative) { Named(t("Relative mouse"), t("For games that turn the view with the mouse.")) }
                SpeedSlider(store: store)
            }
            Section(t("Picture")) {
                Toggle(isOn: $store.cutBars) { Named(t("Cut off black bars"), t("Keeps the pointer in line when the computer adds bars around its desktop. Turn it off while watching a full-screen film.")) }
                Toggle(isOn: $store.floating) { Named(t("Floating buttons"), t("In full screen, for the menu and the keyboard.")) }
            }
            Section(t("Where to search")) {
                Quiet(t("Your own networks are always searched. Add others here, such as 192.168.2.* or 10.0.0.7."))
                ForEach(store.places, id: \.self) { p in
                    HStack {
                        Text(p)
                        Spacer()
                        Button { store.places.removeAll { $0 == p } } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                            .buttonStyle(.borderless).accessibilityLabel(t("Remove {name}", ["name": p]))
                    }
                }
                Button(t("Add")) { model.sheet = .place }
            }
            Section(t("Updates")) {
                Toggle(isOn: $store.checkUpdates) { Named(t("Check when starting"), t("Asks GitHub for the newest version of OpenAurga.")) }
                HStack {
                    Named("OpenAurga \(Net.version)", version)
                    Spacer()
                    if model.checking { ProgressView() } else if model.newer != nil {
                        Button(t("Update")) { model.offerUpdate(always: true) }.buttonStyle(.borderless)
                    } else {
                        Button(t("Check now")) { model.checkUpdate(asked: true) }.buttonStyle(.borderless)
                    }
                }
            }
            Section(t("Troubleshooting")) {
                Toggle(isOn: $store.log) { Named(t("Keep a log"), t("Never holds passcodes, typed text or pictures.")) }
                HStack {
                    Named(t("Log file"), t("Save it to send it with a problem report."))
                    Spacer()
                    Button(t("Save")) {
                        Log.finish()
                        model.sheet = .log
                    }
                    .buttonStyle(.borderless)
                }
            }
            Section(t("Reset")) {
                Button(t("Reset all settings"), role: .destructive) {
                    model.sure(t("Reset all settings?"), t("All settings of this app go back to how they started, including the places to search."), t("Reset"), destructive: true) {
                        store.reset()
                        model.useLanguage()
                        model.root?.useLook()
                        model.say(t("Settings reset."))
                    }
                }
                Quiet(t("Your devices and their passcodes stay."))
            }
        }
        .navigationTitle(t("Settings"))
    }

    private var version: String {
        if model.checking { return t("Checking") }
        if let p = model.problem { return t("Couldn't check: {reason}", ["reason": p]) }
        if let n = model.newer { return t("Version {version} is available.", ["version": n]) }
        return model.checked ? t("This is the newest version.") : ""
    }
}

struct HelpPage: View {
    @ObservedObject var model: AppModel

    private var parts: [(String, [(String, String)])] {
        [
            (t("Touch"), [
                (t("Tap"), t("Click. Tap twice to double-click.")),
                (t("Tap with two fingers"), t("Right-click")),
                (t("Move one finger"), t("Move the pointer")),
                (t("Move two fingers"), t("Scroll")),
                (t("Hold, then move"), t("Drag")),
                (t("Pinch"), t("Zoom the picture")),
                (t("Tap twice with two fingers"), t("Show or hide the keyboard")),
                (t("Tap with three fingers"), t("Open the menu")),
            ]),
            (t("Typing"), [
                (t("The keyboard covers something"), t("In direct and touchscreen mode, one finger moves the picture while the keyboard is open, and two fingers zoom it. A tap still goes to the computer.")),
                (t("Getting into the BIOS"), t("Restart the computer, then choose its key under \"Keep pressing\" in the menu.")),
            ]),
            (t("Full screen"), [
                (t("Turn the device on its side"), t("The picture fills the screen. Turn it back to leave full screen.")),
                (t("Automatic rotation is off"), t("Use the full screen button above the picture, or the one in the menu.")),
            ]),
            (t("Mouse, pen and keyboard"), [
                (t("Connected to this device"), t("They work as on a computer. Ctrl + right-click opens the menu.")),
            ]),
            (t("If something isn't right"), [
                (t("The AURGA isn't found"), t("Check that it has power and is on your network, then add it by its address. If it's new, or not on your Wi-Fi yet, choose \"Set up by Bluetooth\".")
                    + " " + t("If your AURGA is on this network, check that OpenAurga may use the local network. The switch is in the system's settings for this app.")),
                (t("The pointer stops short of the edges"), t("Turn on \"Cut off black bars\". If a film is playing, turn it off instead.")),
                (t("The picture is slow or breaks up"), t("Choose a lower network bandwidth in the menu, or move the AURGA closer to the router.")),
                (t("Touchscreen mode does nothing"), t("Some computers need the AURGA set to USB 2.0, which you change in \"AURGA settings\".")),
                (t("Typed text is missing letters"), t("The AURGA types text on the connected computer and only knows plain English characters.")),
            ]),
        ]
    }

    var body: some View {
        List {
            ForEach(parts, id: \.0) { title, lines in
                Section(title) { ForEach(lines, id: \.0) { Named($0.0, $0.1) } }
            }
            Section(t("About")) {
                Quiet(t("OpenAurga {version}. An independent client for AURGA Viewer, not made or supported by AURGA. It works on your local network and doesn't use an AURGA account.", ["version": Net.version]))
                Quiet(t("Copyright © 2026 the OpenAurga contributors. This is free software under the GNU General Public License version 3, and comes with no warranty. You may share and change it under that licence if you credit OpenAurga."))
                Button(t("Source code")) { UIApplication.shared.open(Net.source) }
            }
            Section(t("Licences")) {
                ForEach([(t("Credit"), "NOTICE.md"), ("GNU General Public License", "LICENSE"), (t("Libraries in this app"), "THIRD-PARTY-LICENSES-ios.txt")], id: \.1) { title, file in
                    Button(title) { model.sheet = .licence(title: title, file: file) }
                }
            }
        }
        .navigationTitle(t("Help"))
    }
}
