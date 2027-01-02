import SwiftUI
import UIKit

/// Everything that asks the user for something.
struct SheetView: View {
    @ObservedObject var model: AppModel
    @ObservedObject var store: Store
    let sheet: AppModel.Sheet

    var body: some View {
        switch sheet {
        case .passcode(let title, let wrong, let yes, let then): PasscodeSheet(title: title, wrong: wrong, yes: yes, then: then)
        case .address:
            LineSheet(title: t("Add by address"), about: t("Your router's list of devices shows the AURGA's address."), yes: t("Add"), hint: "192.168.1.20", numbers: true, needed: true) { text in
                if text.contains("*") || !Core.isPlace(text) { return t("Type the address as four numbers, such as 192.168.1.20.") }
                if store.devices.contains(where: { $0.ip == text }) { return t("That address is already in the list.") }
                store.devices.append(Device(ip: text))
                store.save()
                model.search()
                return nil
            }
        case .place:
            LineSheet(title: t("Search another network"), yes: t("Add"), hint: "192.168.2.*", needed: true) { text in
                guard Core.isPlace(text) else { return t("Type four numbers, or three and a star.") }
                if !store.places.contains(text) { store.places.append(text) }
                model.search()
                return nil
            }
        case .rename(let d):
            LineSheet(title: t("Rename"), about: t("The name is only used in this app."), text: d.title, yes: t("Rename"), most: 40) { text in
                d.nickname = text == d.name ? "" : text
                store.save()
                return nil
            }
        case .value(let title, let about, let text, let most, let secret, let lines, let then):
            LineSheet(title: title, about: about, text: text, yes: t("OK"), most: most, secret: secret, lines: lines) { text in
                then(text)
                return nil
            }
        case .wake(let d): WakeSheet(model: model, store: store, d: d)
        case .join(let n, let canFix, let overBluetooth, let then): JoinSheet(n: n, canFix: canFix, overBluetooth: overBluetooth, then: then)
        case .firmware(let d, let passcode): FirmwareSheet(model: model, d: d, known: passcode)
        case .licence(let title, let file): LicenceSheet(title: title, file: file)
        case .log: ShareSheet(url: Log.url).ignoresSafeArea()
        }
    }
}

/// A form with a button that says yes. `done` returns what is wrong with the answer, or nil if it is fine.
private struct Asking<Content: View>: View {
    let title: String
    let yes: String
    var ready = true
    let done: () -> String?
    @ViewBuilder let content: () -> Content
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                content()
                if let problem { Text(problem).foregroundStyle(Color.bad) }
            }
            .onSubmit(finish)
            .submitLabel(.done)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("Cancel")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button(yes, action: finish).disabled(!ready) }
            }
        }
        .tint(.accent)
        .presentationDetents([.medium, .large])
    }

    private func finish() {
        guard ready else { return }
        problem = done()
        if problem == nil { dismiss() }
    }
}

/// A field for a text as it is, without the help of the keyboard.
private struct Plain: View {
    let hint: String
    @Binding var text: String
    var most = 100
    var secret = false
    var lines = false
    var numbers = false

    var body: some View {
        Group {
            if secret { SecureField(hint, text: $text) } else if lines { TextField(hint, text: $text, axis: .vertical).lineLimit(5...12) } else { TextField(hint, text: $text) }
        }
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .keyboardType(numbers ? .decimalPad : .default)
        // Keeps the system from offering to save the passcode of an AURGA as that of a website.
        .textContentType(secret ? .oneTimeCode : nil)
        .onChange(of: text) { new in
            // Where numbers are written with a comma, the number pad has no dot.
            let fixed = String((numbers ? new.replacingOccurrences(of: ",", with: ".") : new).prefix(most))
            if fixed != new { text = fixed }
        }
    }
}

/// A field for something secret, and the switch that shows it.
private struct Secret: View {
    let hint: String
    @Binding var text: String
    let most: Int
    var show = t("Show the password")
    @State private var shown = false

    var body: some View {
        Plain(hint: hint, text: $text, most: most, secret: !shown)
        Toggle(show, isOn: $shown)
    }
}

private struct LineSheet: View {
    let title: String
    var about = ""
    let yes: String
    var hint = ""
    var most = 100
    var secret = false
    var lines = false
    var numbers = false
    var needed = false
    let done: (String) -> String?
    @State private var text: String
    @FocusState private var focus: Bool

    init(title: String, about: String = "", text: String = "", yes: String, hint: String = "", most: Int = 100, secret: Bool = false, lines: Bool = false, numbers: Bool = false, needed: Bool = false, done: @escaping (String) -> String?) {
        (self.title, self.about, self.yes, self.hint, self.most) = (title, about, yes, hint, most)
        (self.secret, self.lines, self.numbers, self.needed, self.done) = (secret, lines, numbers, needed, done)
        _text = State(initialValue: text)
    }

    private var typed: String { secret ? text : text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        // The number pad has a comma in some countries, where an address needs a point.
        Asking(title: title, yes: yes, ready: !needed || !typed.isEmpty, done: { done(numbers ? typed.replacingOccurrences(of: ",", with: ".") : typed) }) {
            Section {
                if secret {
                    Secret(hint: title, text: $text, most: most, show: most == 16 ? t("Show the passcode") : t("Show the password")).focused($focus)
                } else {
                    Plain(hint: hint.isEmpty ? title : hint, text: $text, most: most, lines: lines, numbers: numbers).focused($focus)
                }
            } footer: {
                if !about.isEmpty { Text(about) }
            }
        }
        .onAppear { focus = true }
    }
}

private struct PasscodeSheet: View {
    let title: String
    let wrong: Bool
    let yes: String
    let then: (String, Bool) -> Void
    @State private var text = ""
    @State private var remember = true
    @FocusState private var focus: Bool

    var body: some View {
        Asking(title: t("Passcode for {name}", ["name": title]), yes: yes, ready: !text.isEmpty, done: {
            then(text, remember)
            return nil
        }) {
            if wrong { Text(t("That passcode wasn't accepted.")).foregroundStyle(Color.bad) }
            Secret(hint: t("Passcode"), text: $text, most: 16, show: t("Show the passcode")).focused($focus)
            Toggle(t("Remember it on this device"), isOn: $remember)
        }
        .onAppear { focus = true }
    }
}

private struct WakeSheet: View {
    let model: AppModel
    let store: Store
    let d: Device
    @State private var other: Bool
    @State private var mac: String

    init(model: AppModel, store: Store, d: Device) {
        (self.model, self.store, self.d) = (model, store, d)
        _other = State(initialValue: !d.mac.isEmpty)
        _mac = State(initialValue: d.mac)
    }

    private var typed: String { mac.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        Asking(title: t("Wake a computer"), yes: t("Wake"), ready: !other || Core.isMac(typed), done: {
            if other { d.mac = typed }
            store.save()
            model.wake(d, mac: other ? typed : "")
            return nil
        }) {
            Section {
                Choice(all: [(false, t("The computer set up in the AURGA's settings"), ""), (true, t("Another computer, by its MAC address"), "")], chosen: other) { other = $0 }
                if other { Plain(hint: "00:11:22:33:44:55", text: $mac, most: 17) }
            } footer: {
                Text(t("The AURGA sends a Wake on LAN signal to a computer on its network. That computer must have Wake on LAN turned on."))
            }
        }
    }
}

/// Asks for what is needed to have the AURGA join a network. `then` gets it in the form that `Core.manage` takes.
private struct JoinSheet: View {
    let n: WifiNetwork?
    let canFix: Bool
    let overBluetooth: Bool
    let then: ([String]) -> Void
    @State private var name = ""
    @State private var password = ""
    @State private var fix = false
    @State private var address = ["", "", "", ""]

    private var secured: Bool { n?.secured != false }

    var body: some View {
        Asking(title: n.map { t("Join {name}", ["name": $0.name]) } ?? t("Join a hidden network"), yes: t("Join"),
               ready: n == nil ? !name.isEmpty : !secured || !password.isEmpty, done: {
            let numbers = address.map { $0.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".") }
            let what = ["join", n?.name ?? name, n?.station ?? "", password] + (fix ? numbers : [])
            let wrong = Core.joinProblem(what)
            if wrong == nil { then(what) }
            return wrong
        }) {
            Section {
                if n == nil { Plain(hint: t("Name of the network"), text: $name, most: 32) }
                if secured { Secret(hint: n == nil ? t("Password, empty if it has none") : t("Password"), text: $password, most: 64) }
            } footer: {
                Text(overBluetooth ? t("This can take half a minute.") : t("The AURGA leaves the network it is on now, and gets a new address. If the password is wrong, you can only reach it by Bluetooth or through its own hotspot."))
            }
            if canFix {
                Section {
                    Toggle(t("Give it a fixed address"), isOn: $fix)
                    if fix {
                        let hints = [t("Address, such as 192.168.1.20"), t("Mask, usually 255.255.255.0"), t("Gateway, such as 192.168.1.1"), t("DNS server, may be empty")]
                        ForEach(0..<4, id: \.self) { Plain(hint: hints[$0], text: $address[$0], most: 15, numbers: true) }
                    }
                } footer: {
                    if fix { Text(t("Only for networks that need it. With wrong numbers, the AURGA can't be reached over this network.")) }
                }
            }
        }
    }
}

/// Shows the firmware of a device, and offers a newer one.
private struct FirmwareSheet: View {
    let model: AppModel
    let d: Device
    /// Nil if it isn't known.
    let known: String?
    @State private var newest: Int?
    @State private var problem: String?
    @State private var sure = false
    @State private var passcode = ""
    @Environment(\.dismiss) private var dismiss

    private var build: Int { Int(d.answer["build"] ?? "") ?? 0 }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(build > 0 ? t("Installed: build {build}", ["build": build]) : t("The installed build isn't known."))
                    if let problem {
                        Text(t("Couldn't check: {reason}", ["reason": problem]))
                    } else if let n = newest {
                        Text(build == 0 ? t("The newest is build {n}.", ["n": n]) : n > build ? t("Newer: build {n}", ["n": n]) : t("Your AURGA is up to date."))
                    } else {
                        HStack {
                            Text(t("Asking aurga.com for the newest version"))
                            Spacer()
                            ProgressView()
                        }
                    }
                }
                if let n = newest, build > 0, n > build { risky }
            }
            .navigationTitle(t("Firmware"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button(t("Close")) { dismiss() } } }
        }
        .tint(.accent)
        .task {
            do { newest = try await Net.newestFirmware() } catch { problem = withoutDot(error.localizedDescription) }
        }
    }

    @ViewBuilder private var risky: some View {
        Section {
            Text(t("This can break your AURGA")).font(.headline).foregroundStyle(Color.bad)
            Text(t("If the power, the network or this app fails while it installs, the AURGA may never start again, and this app can't repair it. Installing firmware is experimental here: it copies what the official app does, and AURGA doesn't support it."))
            Text(t("The official app is the safer way. If you go on, plug the AURGA into a steady power supply, not into a computer that may turn off or sleep.") + " " + t("Stay close to the router, and don't leave this app until it is done."))
        }
        Section {
            if known == nil && d.answer["secured"] == "1" { Secret(hint: t("Passcode, if it has one"), text: $passcode, most: 16, show: t("Show the passcode")) }
            Toggle(t("I understand that my AURGA could stop working for good"), isOn: $sure)
            Button(t("Install"), role: .destructive) {
                dismiss()
                model.installFirmware(d, passcode: known ?? passcode)
            }
            .disabled(!sure)
        }
    }
}

private struct LicenceSheet: View {
    let title: String
    let file: String
    @Environment(\.dismiss) private var dismiss

    private var text: String {
        Bundle.main.url(forResource: file, withExtension: nil).flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? t("The text is missing from this app.")
    }

    var body: some View {
        NavigationStack {
            LongText(text: text)
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button(t("Close")) { dismiss() } } }
        }
        .tint(.accent)
    }
}

/// Lays out only what can be seen, which a `Text` of this length doesn't.
private struct LongText: UIViewRepresentable {
    let text: String

    func makeUIView(context: Context) -> UITextView {
        let v = UITextView()
        v.isEditable = false
        v.font = .preferredFont(forTextStyle: .footnote)
        v.adjustsFontForContentSizeCategory = true
        v.textContainerInset = UIEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
        v.semanticContentAttribute = .forceLeftToRight
        v.text = text
        return v
    }

    func updateUIView(_ v: UITextView, context: Context) {}
}

private struct ShareSheet: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: [url], applicationActivities: nil) }
    func updateUIViewController(_ c: UIActivityViewController, context: Context) {}
}
