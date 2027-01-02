import SwiftUI

private struct Waiting: View {
    let text: String

    var body: some View {
        HStack(spacing: 12) {
            ProgressView()
            Text(text)
        }
    }
}

/// Finds an AURGA over Bluetooth.
struct BluetoothPage: View {
    @ObservedObject var model: AppModel
    @ObservedObject var bluetooth: Bluetooth

    var body: some View {
        List {
            Section { Quiet(t("Use this for a new AURGA, or for one that isn't on your Wi-Fi. It needs power and has to be in the same room.")) }
            ForEach(bluetooth.heard) { h in Section { row(h) } }
            if let missing = bluetooth.missing {
                Section {
                    Text(missing).foregroundStyle(Color.bad)
                    if bluetooth.forbidden { Button(t("Open settings")) { model.openSettings() } }
                    Button(t("Try again")) { bluetooth.search() }
                }
            } else if bluetooth.heard.isEmpty {
                Section {
                    Waiting(text: t("Looking for an AURGA nearby"))
                    Quiet(t("If none appears, unplug the AURGA, plug it in again and wait a minute. Close the official app, because only one app can be connected at a time."))
                }
            }
        }
        .navigationTitle(t("Set up by Bluetooth"))
        .navigationBarTitleDisplayMode(.inline)
    }

    private func row(_ h: Bluetooth.Heard) -> some View {
        let known = model.store.devices.first { $0.id.lowercased() == h.id.lowercased() }
        let strength = h.signal >= -60 ? t("Strong signal") : h.signal >= -80 ? t("Good signal") : t("Weak signal, move closer")
        let name = h.name.isEmpty ? "AURGA" : h.name
        return HStack {
            Named(name, strength + (known.map { "\n" + t("In your list as {name}", ["name": $0.title]) } ?? ""))
            Spacer()
            Button(t("Settings")) { model.open(Management(title: name, id: h.id, ip: "", device: h.device.identifier, passcode: known?.passcode ?? "")) }
                .buttonStyle(.borderedProminent).tint(.fill)
        }
    }
}

/// The settings of an AURGA itself.
struct DeviceSettingsPage: View {
    @ObservedObject var model: AppModel
    @ObservedObject var m: Management
    /// Code, name and channels of every country.
    @State private var regions: [(code: String, name: String, channels: [String])] = []

    var body: some View {
        Form {
            if let p = m.problem {
                Section { Text(m.info == nil ? t("Couldn't open the settings: {reason}.", ["reason": p]) : t("That didn't work: {reason}.", ["reason": p])).foregroundStyle(Color.bad) }
            }
            if let busy = m.busy {
                Section { Waiting(text: busy) }
            } else if let i = m.info, let e = m.edit {
                settings(i, e)
            } else {
                Section {
                    Quiet(m.needsPasscode ? t("This AURGA asks for its passcode.") : t("Nothing was changed."))
                    Button(t("Try again")) { if m.needsPasscode { model.askPasscode(m) } else { model.load(m, remember: false) } }
                }
            }
        }
        .navigationTitle(m.title)
        .navigationBarTitleDisplayMode(.inline)
        .safeAreaInset(edge: .bottom) { saveBar }
        .onAppear {
            let all = Core.regions()
            regions = stride(from: 0, to: all.count - 2, by: 3).map { (all[$0], all[$0 + 1], all[$0 + 2].components(separatedBy: " ")) }
        }
    }

    private func change(_ f: (inout Config) -> Void) {
        guard var e = m.edit else { return }
        f(&e)
        m.edit = e
    }

    private func row(_ title: String, _ value: String, tap: @escaping () -> Void) -> some View {
        Button(action: tap) {
            HStack {
                Text(title).foregroundStyle(Color.primary)
                Spacer()
                Text(value).foregroundStyle(.secondary).multilineTextAlignment(.trailing)
                Image(systemName: "chevron.forward").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
            }
            .contentShape(Rectangle())
        }
        .accessibilityHint(t("Change"))
    }

    private func value(_ title: String, _ about: String, _ text: String, _ most: Int, secret: Bool = false, lines: Bool = false, then: @escaping (String) -> Void) {
        model.sheet = .value(title: title, about: about, text: text, most: most, secret: secret, lines: lines, then: then)
    }

    /// For everything after which the AURGA goes away for a while.
    private func away(_ what: [String], _ busy: String, _ title: String, _ text: String) {
        m.order(what, busy) { word, _ in if word == "away" { model.leave(title, text) } }
    }

    @ViewBuilder private func settings(_ i: Info, _ e: Config) -> some View {
        Section {
            Quiet((m.overBluetooth ? t("Connected by Bluetooth") : t("Connected over the network")) + "   " + t("Firmware {build}", ["build": i.build]))
        }
        wifi(i)
        Section(t("Name and passcode")) {
            row(t("Name"), e.name) { value(t("Name"), t("Also the name of its hotspot."), e.name, 32) { v in change { $0.name = v } } }
            row(t("Passcode"), e.passcode.isEmpty ? t("None") : t("Set")) {
                value(t("Passcode"), t("4 to 16 characters. Leave it empty for no passcode."), e.passcode, 16, secret: true) { v in change { $0.passcode = v } }
            }
        }
        hotspot(i, e)
        if i.hasWake {
            Section("Wake on LAN") {
                row(t("MAC address"), e.wakeMac.isEmpty ? t("None") : e.wakeMac) {
                    value(t("MAC address"), t("Of the computer that \"Wake a computer\" starts, such as 00:11:22:33:44:55. Leave it empty for none."), e.wakeMac, 17) { v in
                        let tidy = Core.tidyMac(v)
                        change { $0.wakeMac = tidy.isEmpty ? v : tidy }
                    }
                }
                row(t("Port"), e.wakePort == "0" ? t("The usual one") : e.wakePort) {
                    value(t("Port"), t("Leave it empty for the usual one."), e.wakePort == "0" ? "" : e.wakePort, 5) { v in change { $0.wakePort = v.isEmpty ? "0" : v } }
                }
            }
        }
        if i.hasUsb { usb(i) }
        if i.hasMaintenance { wireguard(i) }
        care(i)
    }

    private func wifi(_ i: Info) -> some View {
        Section(t("Wi-Fi network")) {
            Named(i.network.isEmpty ? t("Not on a Wi-Fi network") : i.network,
                  i.network.isEmpty ? t("Choose yours to use the AURGA from every room.") : i.onNetwork ? t("Connected, with the address {ip}", ["ip": i.ip]) : t("Not connected at the moment"))
            if !i.network.isEmpty { Button(t("Forget"), role: .destructive) { forget(i) } }
            Button(m.networks == nil ? t("Choose a network") : t("Look again")) { m.order(["networks"], t("Looking for Wi-Fi networks, which takes a few seconds")) }
            Button(t("Hidden network")) { join(i, nil) }
            if let all = m.networks {
                if all.isEmpty { Quiet(t("The AURGA sees no networks. Try again, or move it closer to the router.")) }
                ForEach(all) { n in
                    HStack {
                        Named(n.name, signal(n))
                        Spacer()
                        Button(t("Join")) { join(i, n) }.buttonStyle(.bordered)
                    }
                }
            }
        }
    }

    private func forget(_ i: Info) {
        model.sure(t("Forget this network?"), t("The AURGA leaves this network. After that, you can only reach it by Bluetooth or through its own hotspot."), t("Forget"), destructive: true) {
            m.order(["forget", i.network, i.station], t("Forgetting the network")) { word, _ in
                guard word == "away" else { return }
                if m.overBluetooth { return model.load(m, remember: false) }
                model.leave(t("Network forgotten"), t("{title} leaves \"{name}\". You can still reach it by Bluetooth, or through its own hotspot.", ["title": m.title, "name": i.network]))
            }
        }
    }

    private func signal(_ n: WifiNetwork) -> String {
        let band = n.channel > 14 ? "5 GHz" : "2.4 GHz"
        return n.secured ? t("Signal {percent}%, {band}", ["percent": n.signal, "band": band]) : t("Signal {percent}%, {band}, no password", ["percent": n.signal, "band": band])
    }

    private func join(_ i: Info, _ n: WifiNetwork?) {
        model.sheet = .join(n, canFix: i.hasFixedAddress, overBluetooth: m.overBluetooth) { what in
            let name = what[1]
            m.order(what, t("Joining {name}, which can take half a minute", ["name": name])) { word, data in
                guard word == "joined" else { return }
                let ip = data.first ?? ""
                if !ip.isEmpty {
                    let store = model.store
                    let d = model.entry(m) ?? {
                        let new = Device(id: m.id, name: i.config.name)
                        store.devices.append(new)
                        return new
                    }()
                    d.ip = ip
                    store.save()
                    model.leave(t("Connected to your Wi-Fi"), t("{title} is on \"{name}\" now, with the address {ip}. If you are on the same network, you can connect.", ["title": m.title, "name": name, "ip": ip]))
                } else if m.overBluetooth {
                    m.problem = t("the AURGA hasn't got onto \"{name}\". The password may be wrong, or the signal too weak", ["name": name])
                } else {
                    model.leave(t("Switching networks"), t("{title} is switching to \"{name}\" and gets a new address there. It appears in the list again if you are on the same network.", ["title": m.title, "name": name]) + "\n\n" + t("If it doesn't come back in two minutes, the password may be wrong: use \"Set up by Bluetooth\" or join the AURGA's own hotspot to try again."))
                }
            }
        }
    }

    private func hotspot(_ i: Info, _ e: Config) -> some View {
        let here = regions.first { $0.code == e.country }
        return Section(t("The AURGA's own hotspot")) {
            row(t("Password"), e.hotspotPassword.isEmpty ? t("None, so anyone can join") : t("Set")) {
                value(t("Hotspot password"), t("8 to 32 characters. Leave it empty for an open hotspot."), e.hotspotPassword, 32, secret: true) { v in change { $0.hotspotPassword = v } }
            }
            Picker(t("Country"), selection: Binding(get: { e.country }, set: { code in
                guard let r = regions.first(where: { $0.code == code }) else { return }
                change {
                    $0.country = code
                    if !r.channels.contains($0.channel) { $0.channel = r.channels[0] }
                }
            })) {
                if here == nil { Text(e.country).tag(e.country) }
                ForEach(regions, id: \.code) { Text($0.name).tag($0.code) }
            }
            .pickerStyle(.navigationLink)
            Picker(t("Channel"), selection: Binding(get: { e.channel }, set: { c in change { $0.channel = c } })) {
                let channels = here?.channels ?? []
                if !channels.contains(e.channel) { Text(e.channel).tag(e.channel) }
                ForEach(channels, id: \.self) { Text($0).tag($0) }
            }
            if i.hasAutoOff {
                Toggle(isOn: Binding(get: { e.autoOff }, set: { on in change { $0.autoOff = on } })) {
                    Named(t("Turn off while on Wi-Fi"), t("Turns the hotspot off while the AURGA is on your network."))
                }
            }
        }
    }

    private func usb(_ i: Info) -> some View {
        Section {
            HStack {
                Named(t("USB mode"), i.usb == "1" ? "USB 2.0" : "USB 1.1")
                Spacer()
                Button(i.usb == "1" ? t("Use 1.1") : t("Use 2.0")) {
                    model.sure(t("Change the USB mode?"), t("The AURGA restarts, which takes about a minute."), t("Change")) {
                        away(["usb", i.usb == "1" ? "0" : "1"], t("Changing the USB mode"), t("Restarting your AURGA"), restarting)
                    }
                }
                .buttonStyle(.borderless)
            }
        } header: {
            Text(t("Keyboard and mouse connection"))
        } footer: {
            Text(t("USB 2.0 is smoother. USB 1.1 helps if the computer or its BIOS doesn't react to the keyboard.") + " " + t("\"Touchscreen for Windows\" needs USB 2.0."))
        }
    }

    private var restarting: String { t("{title} is restarting. It appears in the list again in about a minute.", ["title": m.title]) }

    private func wireguard(_ i: Info) -> some View {
        Section("WireGuard") {
            Named(i.wireguard ? t("On") : t("Off"), t("Has the AURGA join a WireGuard network of your own."))
            Button(i.wireguard ? t("Replace") : t("Set up")) {
                value("WireGuard", t("Paste the configuration, which begins with [Interface]."), "", 8000, lines: true) { text in
                    if text.contains("[Interface]") && text.contains("[Peer]") { return m.order(["wireguard", text], t("Setting up WireGuard")) }
                    model.message(t("That isn't a configuration"), t("It needs a part that begins with [Interface] and one that begins with [Peer]."))
                }
            }
            if i.wireguard { Button(t("Turn off")) { m.order(["wireguard", ""], t("Turning WireGuard off")) } }
        }
    }

    @ViewBuilder private func care(_ i: Info) -> some View {
        let d = m.overBluetooth ? nil : model.entry(m)
        if d != nil || i.hasMaintenance {
            Section(t("Maintenance")) {
                if let d {
                    HStack {
                        Named(t("Firmware"), t("Build {build}", ["build": i.build]))
                        Spacer()
                        Button(t("Check")) { model.sheet = .firmware(d, passcode: m.passcode) }.buttonStyle(.borderless)
                    }
                }
                if i.hasMaintenance {
                    Button(t("Restart the AURGA")) {
                        model.sure(t("Restart your AURGA?"), t("Nobody can use it for about a minute. Its settings stay."), t("Restart")) {
                            away(["restart"], t("Restarting"), t("Restarting your AURGA"), restarting)
                        }
                    }
                    Button(t("Factory settings"), role: .destructive, action: reset)
                }
            }
        }
    }

    private func reset() {
        model.sure(t("Erase all of the AURGA's settings?"), t("The AURGA forgets its name, its passcode, your Wi-Fi and everything else on this page. This can't be undone.") + "\n\n" + t("You then have to set it up again, by Bluetooth or through its hotspot."), t("Erase"), destructive: true) {
            m.order(["reset"], t("Resetting")) { word, _ in
                guard word == "away" else { return }
                if let d = model.entry(m) {
                    d.passcode = nil
                    model.store.save()
                }
                model.leave(t("Resetting your AURGA"), t("{title} restarts with its factory settings. In about two minutes, use \"Set up by Bluetooth\" to connect it to your Wi-Fi again.", ["title": m.title]))
            }
        }
    }

    /// What is below the page while there is something to save.
    @ViewBuilder private var saveBar: some View {
        if let i = m.info, let e = m.edit, e != i.config, m.busy == nil {
            let wrong = Core.problem(e.list)
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(t("Unsaved changes")).fontWeight(.semibold)
                    Text(wrong ?? t("Nothing changes until you save.")).font(.footnote).foregroundStyle(wrong == nil ? Color.secondary : Color.bad)
                }
                Spacer()
                Button(t("Undo")) { m.edit = i.config }.buttonStyle(.bordered)
                Button(t("Save")) { save(i, e) }.buttonStyle(.borderedProminent).tint(.fill).disabled(wrong != nil)
            }
            .padding(.horizontal, 16).padding(.vertical, 10)
            .background(.bar)
        }
    }

    private func save(_ i: Info, _ e: Config) {
        let risks = Config.risks(i.config, e)
        let restarts = Config.restarts(i.config, e)
        let go = {
            m.order(["save"] + i.config.list + e.list, t("Saving")) { word, _ in
                switch word {
                case "info":
                    model.keep(m)
                    model.say(t("Saved on your AURGA."))
                case "away":
                    model.keep(m)
                    model.leave(restarts ? t("Restarting your AURGA") : t("Saved"), t("{title} appears in the list again in about a minute.", ["title": m.title]))
                case "passcode": model.askPasscode(m)
                // What the user typed isn't lost.
                default: m.edit = e
                }
            }
        }
        if risks.isEmpty { go() } else { model.sure(t("Save these changes?"), risks.joined(separator: "\n\n"), t("Save"), then: go) }
    }
}
