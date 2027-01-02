import SwiftUI
import UIKit

/// Everything that goes on outside of the picture: searching, connecting and asking. Lives on the main thread.
final class AppModel: ObservableObject {
    enum Tab { case devices, settings, help }

    /// The pages above the device list.
    enum Page: Hashable {
        case bluetooth
        case settings(Management)

        static func == (a: Page, b: Page) -> Bool {
            switch (a, b) {
            case (.bluetooth, .bluetooth): return true
            case (.settings(let a), .settings(let b)): return a === b
            default: return false
            }
        }

        func hash(into h: inout Hasher) { if case .settings(let m) = self { h.combine(ObjectIdentifier(m)) } }
    }

    /// What asks the user for something that needs more than a question.
    enum Sheet: Identifiable {
        case passcode(title: String, wrong: Bool, yes: String, then: (String, Bool) -> Void)
        case address
        case place
        case rename(Device)
        case wake(Device)
        case value(title: String, about: String, text: String, most: Int, secret: Bool, lines: Bool, then: (String) -> Void)
        case join(WifiNetwork?, canFix: Bool, overBluetooth: Bool, then: ([String]) -> Void)
        case firmware(Device, passcode: String?)
        case licence(title: String, file: String)
        case log

        var id: String { "\(self)".prefix { $0 != "(" }.description }
    }

    let store = Store()
    weak var root: RootController?

    @Published var tab = Tab.devices
    @Published var path: [Page] = [] {
        didSet {
            for case .settings(let m) in oldValue where !path.contains(.settings(m)) { m.close() }
            if oldValue.contains(.bluetooth) && !path.contains(.bluetooth) { bluetooth.stop() }
        }
    }
    @Published var sheet: Sheet?
    /// A word on something that was done, shown for a moment.
    @Published var said: String?
    let bluetooth = Bluetooth()

    init() { Words.use(store.language) }

    func useLanguage() {
        Words.use(store.language)
        objectWillChange.send()
    }

    // Short questions

    func message(_ title: String, _ text: String) { ask(title, text, [UIAlertAction(title: t("Close"), style: .cancel)]) }

    func sure(_ title: String, _ text: String, _ yes: String, destructive: Bool = false, then: @escaping () -> Void) {
        ask(title, text, [UIAlertAction(title: t("Cancel"), style: .cancel), UIAlertAction(title: yes, style: destructive ? .destructive : .default) { _ in then() }])
    }

    func ask(_ title: String, _ text: String, _ actions: [UIAlertAction]) {
        let a = UIAlertController(title: title, message: text, preferredStyle: .alert)
        actions.forEach(a.addAction)
        present(a)
    }

    /// Shows this above everything else, once nothing is on its way in or out.
    func present(_ new: UIViewController, tries: Int = 20) {
        var top: UIViewController? = root
        while let next = top?.presentedViewController { top = next }
        guard let top else { return }
        if top.isBeingDismissed || top.isBeingPresented {
            guard tries > 0 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { self.present(new, tries: tries - 1) }
            return
        }
        top.present(new, animated: true)
    }

    /// Shows this page for asking, once an earlier one is gone.
    func show(_ new: Sheet, tries: Int = 20) {
        guard sheet != nil || root?.presentedViewController != nil, tries > 0 else { return sheet = new }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.show(new, tries: tries - 1) }
    }

    private var sayings = 0

    func say(_ text: String) {
        said = text
        sayings += 1
        let mine = sayings
        UIAccessibility.post(notification: .announcement, argument: text)
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { if self.sayings == mine { self.said = nil } }
    }

    // Searching

    @Published private(set) var searched = false
    @Published private(set) var onNetwork = true
    private var running = false
    private var searching = false
    private var again = false
    private var next: DispatchWorkItem?

    /// The app came to the front.
    func start() {
        guard !running else { return }
        running = true
        if path.last == .bluetooth { bluetooth.search() }
        search()
        // The app may stay in memory for weeks.
        if store.checkUpdates && Date().timeIntervalSince(checkedAt ?? .distantPast) > 24 * 60 * 60 { checkUpdate(asked: false) }
        offerUpdate()
        if let i = interrupted {
            interrupted = nil
            connect(i.device, passcode: i.passcode, remember: i.remember)
        }
    }

    /// The app went to the back. The system soon stops it there, and cuts its connections.
    func stop() {
        running = false
        bluetooth.stop()
        next?.cancel()
        if let attempt {
            interrupted = attempt
            let task = UIApplication.shared.beginBackgroundTask()
            end { UIApplication.shared.endBackgroundTask(task) }
        }
    }

    func search() {
        next?.cancel()
        // While connected there is nobody to see the list.
        guard running, attempt == nil else { return }
        if searching {
            again = true
            return
        }
        searching = true
        let places = Net.places()
        var all = places + store.places + store.devices.map(\.ip)
        all.removeAll(where: \.isEmpty)
        DispatchQueue.global(qos: .userInitiated).async {
            let found = Core.discover(all)
            DispatchQueue.main.async { self.searched(found, places.count) }
        }
    }

    private func searched(_ found: [String], _ networks: Int) {
        searching = false
        if !searched || found.count != store.devices.filter(\.online).count { Log.line("search: \(networks) networks, \(found.count) devices answered") }
        onNetwork = networks > 0
        searched = true
        store.found(found)
        store.objectWillChange.send()
        guard running else { return }
        if again {
            again = false
            return search()
        }
        let w = DispatchWorkItem { [weak self] in self?.search() }
        next = w
        DispatchQueue.main.asyncAfter(deadline: .now() + (store.devices.contains(where: \.online) ? 15 : 4), execute: w)
    }

    // Connecting

    /// The connection, from the first attempt until it ends.
    final class Attempt {
        let device: Device
        let passcode: String
        let remember: Bool
        let session: Session
        let sound: SoundPlayer

        init(_ device: Device, _ passcode: String, _ remember: Bool, _ session: Session, _ sound: SoundPlayer) {
            (self.device, self.passcode, self.remember, self.session, self.sound) = (device, passcode, remember, session, sound)
        }
    }

    private var attempt: Attempt?
    /// Connects again once the app comes back to the front.
    private var interrupted: Attempt?
    /// The device that is being connected to, until the picture is there.
    @Published private(set) var connecting: Device?
    private weak var screen: SessionController?

    /// Asks for the passcode if it isn't known, then connects.
    func connect(_ d: Device) { connect(d, passcode: d.passcode ?? "", remember: d.passcode != nil) }

    func connect(_ d: Device, passcode: String, remember: Bool) {
        end()
        let local = !Net.places().isEmpty
        Log.line("connecting, Wi-Fi or cable: \(local)")
        guard let session = Session(ip: d.ip, id: d.id, passcode: passcode, sound: store.sound, input: store.input, quality: d.quality) else {
            return message(t("Couldn't connect to {name}", ["name": d.title]), t("This device isn't on Wi-Fi. The AURGA has to be on the same network."))
        }
        let a = Attempt(d, passcode, remember, session, SoundPlayer(session: session, muted: !store.sound))
        attempt = a
        connecting = d
        onNetwork = local
        Thread.detachNewThread { [weak self] in
            while true {
                switch session.nextNews(wait: 500) {
                case .closed: return
                case .nothing: continue
                case .some(let line): DispatchQueue.main.async { if let self, self.attempt === a { self.news(a, line) } }
                }
            }
        }
    }

    func giveUp() {
        Log.line("connecting was cancelled")
        end()
        search()
    }

    private func news(_ a: Attempt, _ line: [String]) {
        if line[0] != "stats" { Log.line("session: \(line.joined(separator: " "))") }
        switch line[0] {
        case "connected": connected(a)
        case "reconnecting": screen?.connected(false)
        case "signal": screen?.signal(line.last == "1")
        case "stats": screen?.stats(line.dropFirst().map { Int($0) ?? 0 })
        case "passcode":
            let wrong = line.last == "1"
            end()
            if wrong && a.device.passcode != nil { a.device.passcode = nil }
            search()
            show(.passcode(title: a.device.title, wrong: wrong, yes: t("Connect")) { [weak self] in self?.connect(a.device, passcode: $0, remember: $1) })
        case "failed":
            end()
            search()
            message(t("Couldn't connect to {name}", ["name": a.device.title]), line.count > 1 ? line[1] : t("The connection ended."))
        default: break
        }
    }

    private func connected(_ a: Attempt) {
        if let screen { return screen.connected(true) }
        connecting = nil
        if a.remember && a.device.passcode != a.passcode && !a.passcode.isEmpty {
            a.device.passcode = a.passcode
            store.save()
        }
        let s = SessionController(model: self, device: a.device, session: a.session, sound: a.sound)
        screen = s
        UIApplication.shared.isIdleTimerDisabled = true
        root?.show(s)
    }

    /// Ends the connection, if there is one, and goes back to the device list.
    private func end(then: @escaping () -> Void = {}) {
        guard let a = attempt else { return then() }
        attempt = nil
        connecting = nil
        if let s = screen {
            s.end()
            screen = nil
            UIApplication.shared.isIdleTimerDisabled = false
            s.presentedViewController?.dismiss(animated: false)
            root?.presentedViewController?.dismiss(animated: false)
            root?.show(nil)
        }
        // Saying goodbye to the AURGA can take a moment.
        DispatchQueue.global(qos: .userInitiated).async {
            a.session.stop()
            a.sound.stop()
            DispatchQueue.main.async(execute: then)
        }
    }

    func disconnect() {
        Log.line("disconnected by the user")
        end()
        search()
    }

    // The AURGA's settings

    func open(_ d: Device) { open(Management(title: d.title, id: d.id, ip: d.ip, device: nil, passcode: d.passcode ?? "")) }

    func open(_ m: Management) {
        bluetooth.stop()
        path.append(.settings(m))
        load(m, remember: false)
    }

    /// The entry in the list for the AURGA whose settings are open.
    func entry(_ m: Management) -> Device? {
        store.devices.first {
            !m.id.isEmpty && !$0.id.isEmpty ? $0.id.lowercased() == m.id.lowercased() : !m.ip.isEmpty && $0.ip == m.ip
        }
    }

    func load(_ m: Management, remember: Bool) {
        m.order(["load"], t("Connecting")) { [weak self] word, _ in
            if word == "info" && remember { self?.keep(m, always: true) }
            if word == "passcode" { self?.askPasscode(m) }
        }
    }

    func askPasscode(_ m: Management) {
        show(.passcode(title: m.title, wrong: !m.passcode.isEmpty, yes: t("Continue")) { [weak self] code, remember in
            m.passcode = code
            self?.load(m, remember: remember)
        })
    }

    /// Remembers the passcode that counts now, but only where the user chose to have one remembered.
    func keep(_ m: Management, always: Bool = false) {
        guard let d = entry(m), d.passcode != nil || always, d.passcode != m.passcode else { return }
        d.passcode = m.passcode.isEmpty ? nil : m.passcode
        store.save()
    }

    /// Back to the list, with a word on what happens next.
    func leave(_ title: String, _ text: String) {
        path = []
        search()
        message(title, text)
    }

    func wake(_ d: Device, mac: String, then: ((String) -> Void)? = nil) {
        let (ip, id) = (d.ip, d.id)
        DispatchQueue.global(qos: .userInitiated).async {
            let problem = Core.wake(ip: ip, id: id, mac: mac)
            DispatchQueue.main.async {
                let text = problem.map { t("Couldn't send the wake request: {reason}.", ["reason": $0]) } ?? t("Asked your AURGA to wake the computer.")
                if let then { then(text) } else { self.say(text) }
            }
        }
    }

    // Firmware

    /// How far an update of the firmware has come: what it does, and percent.
    @Published private(set) var installing: (kind: Int, percent: Int)?

    func installFirmware(_ d: Device, passcode: String) {
        path = []
        installing = (0, 0)
        UIApplication.shared.isIdleTimerDisabled = true
        // Gives it some more time if the user leaves the app in spite of the warning.
        let task = UIApplication.shared.beginBackgroundTask()
        Log.line("installing firmware")
        let ip = d.ip
        let step = { (kind: Int, percent: Int) in DispatchQueue.main.async { if self.installing != nil { self.installing = (kind, percent) } } }
        Thread.detachNewThread {
            let r = Core.updateFirmware(ip: ip, passcode: passcode, fetch: { host, path in
                URL(string: "https://\(host)\(path)").flatMap { Net.fetchLarge($0) { step(0, $0) } }
            }, step: step)
            let (word, text) = (r.first ?? "", r.count > 1 ? r[1] : "")
            Log.line("installing firmware: \(word), \(text)")
            DispatchQueue.main.async {
                self.installing = nil
                UIApplication.shared.isIdleTimerDisabled = false
                UIApplication.shared.endBackgroundTask(task)
                self.search()
                switch word {
                case "done": self.message(t("Firmware installed"), t("Your AURGA is back and runs build {n}.", ["n": text]))
                case "before": self.message(t("The firmware wasn't installed"), t("It stopped before anything was sent: {reason}. Nothing was changed on your AURGA.", ["reason": text]))
                default: self.message(t("It isn't certain what happened"), text)
                }
            }
        }
    }

    // New versions

    @Published private(set) var checking = false
    @Published private(set) var checked = false
    @Published private(set) var newer: String?
    @Published private(set) var problem: String?
    private var checkedAt: Date?
    private var offer = false

    /// `asked` is whether the user wants to know, also about a version they skipped.
    func checkUpdate(asked: Bool) {
        guard !checking else { return }
        checking = true
        problem = nil
        Task { @MainActor in
            do {
                newer = try await Net.newerVersion()
                checked = true
                offer = newer != nil && (asked || newer != store.skipUpdate)
            } catch {
                checked = false
                problem = withoutDot(error.localizedDescription)
                Log.line("update check: \(error.localizedDescription)")
            }
            checkedAt = Date()
            checking = false
            offerUpdate()
        }
    }

    func offerUpdate(always: Bool = false) {
        guard let newer, offer || always, running, attempt == nil, interrupted == nil, path.isEmpty, sheet == nil, installing == nil else { return }
        offer = false
        let about = t("You have {version}.", ["version": Net.version]) + "\n\n" + t("Install it in the same way as this one. Your devices and settings stay.")
        ask(t("OpenAurga {version} is available", ["version": newer]), about, [
            UIAlertAction(title: t("Open the download page"), style: .default) { _ in
                UIApplication.shared.open(Net.source.appendingPathComponent("releases/tag/v\(newer)"))
            },
            UIAlertAction(title: t("Skip this version"), style: .default) { [store] _ in store.skipUpdate = newer },
            UIAlertAction(title: t("Later"), style: .cancel),
        ])
    }

    /// The page of this app in the system's settings, with its permissions.
    func openSettings() { UIApplication.shared.open(URL(string: UIApplication.openSettingsURLString)!) }
}

/// Why the app asks for permissions. The system shows these, in the files that `tools/ios/strings.py` makes.
enum Purposes {
    static let NSLocalNetworkUsageDescription = mark("OpenAurga looks for your AURGA on this network and connects to it.")
    static let NSBluetoothAlwaysUsageDescription = mark("OpenAurga uses Bluetooth to find an AURGA nearby and change its settings.")
}
