import Foundation

/// What the user can change on one page. The AURGA takes all of it at once. The order is that of manage.rs.
struct Config: Equatable {
    var name, passcode, hotspotPassword, country, channel: String
    var autoOff: Bool
    var wakeMac, wakePort: String

    init(_ t: [String]) {
        (name, passcode, hotspotPassword, country, channel) = (t[0], t[1], t[2], t[3], t[4])
        autoOff = t[5] == "1"
        (wakeMac, wakePort) = (t[6], t[7])
    }

    var list: [String] { [name, passcode, hotspotPassword, country, channel, autoOff ? "1" : "0", wakeMac, wakePort] }

    /// Whether the AURGA restarts to use the new settings.
    static func restarts(_ a: Config, _ b: Config) -> Bool { a.name != b.name || a.hotspotPassword != b.hotspotPassword || a.country != b.country }

    /// What saving does that the user may not expect.
    static func risks(_ a: Config, _ b: Config) -> [String] {
        var all: [String] = []
        if a.passcode != b.passcode {
            all.append(b.passcode.isEmpty
                ? t("The passcode is removed. Everyone on the same network can then see and control the connected computer.")
                : t("The new passcode counts from now on, for every app and device that connects. Make a note of it, because this app can't recover a forgotten one."))
        }
        if a.hotspotPassword != b.hotspotPassword {
            all.append(b.hotspotPassword.isEmpty ? t("The hotspot is open, so anyone nearby can join it.") : t("Everything that uses the AURGA's hotspot needs its new password."))
        }
        if a.name != b.name { all.append(t("The AURGA's hotspot is then called \"{name}\".", ["name": b.name])) }
        if !a.autoOff && b.autoOff { all.append(t("The hotspot turns off while the AURGA is on your Wi-Fi, so only Wi-Fi and Bluetooth are left to reach it.")) }
        if restarts(a, b) { all.append(t("The AURGA restarts, which takes about a minute.")) }
        return all
    }
}

/// What the AURGA says about itself.
struct Info {
    let config: Config
    let id, build, network, station, ip: String
    let onNetwork: Bool
    let usb: String
    let wireguard, hasWake, hasFixedAddress, hasAutoOff, hasUsb, hasMaintenance: Bool

    init?(_ t: [String]) {
        guard t.count >= 17, t[16].count >= 5 else { return nil }
        config = Config(t)
        (id, build, network, station, ip) = (t[8], t[9], t[10], t[11], t[12])
        onNetwork = t[13] == "1"
        usb = t[14]
        wireguard = t[15] == "1"
        let can = t[16].map { $0 == "1" }
        (hasWake, hasFixedAddress, hasAutoOff, hasUsb, hasMaintenance) = (can[0], can[1], can[2], can[3], can[4])
    }
}

struct WifiNetwork: Identifiable {
    let name, station: String
    let secured: Bool
    let signal, channel: Int
    var id: String { station + name }
}

/// The connection to an AURGA whose settings are open. Lives on the main thread.
final class Management: ObservableObject, Identifiable {
    let title: String
    private(set) var id: String
    let ip: String
    private let device: UUID?
    var passcode: String
    var overBluetooth: Bool { device != nil }

    @Published private(set) var info: Info?
    /// The settings as the user has changed them.
    @Published var edit: Config?
    @Published private(set) var networks: [WifiNetwork]?
    /// What is going on, in words for the user.
    @Published private(set) var busy: String?
    @Published var problem: String?
    @Published private(set) var needsPasscode = false

    private let worker = DispatchQueue(label: "device settings")
    /// Only for the worker.
    private var link: BluetoothLink?
    private var closed = false

    init(title: String, id: String, ip: String, device: UUID?, passcode: String) {
        self.title = title
        self.id = id
        self.ip = ip
        self.device = device
        self.passcode = passcode
    }

    /// `then` gets what happened, "info", "networks", "joined", "away", "passcode" or "problem", and what came with it.
    func order(_ what: [String], _ busy: String, then: @escaping (String, [String]) -> Void = { _, _ in }) {
        self.busy = busy
        problem = nil
        needsPasscode = false
        let code = passcode
        worker.async { [self] in
            var r: [String]
            do {
                if let device, link == nil { link = try BluetoothLink.open(device) }
                r = Core.manage(ip: ip, link: link, passcode: code, what: what)
            } catch {
                r = ["problem", code, t("the Bluetooth connection failed: {reason}", ["reason": error.localizedDescription])]
            }
            if r.count < 2 { r = ["problem", code, ""] }
            // A new attempt makes a new connection.
            if r[0] == "problem" {
                link?.close()
                link = nil
            }
            Log.line("device settings: \(what[0]) over \(overBluetooth ? "Bluetooth" : "the network"): \(r[0])\(r[0] == "problem" ? ", \(r.last!)" : "")")
            DispatchQueue.main.async { [self] in if !closed { done(r[0], r[1], Array(r.dropFirst(2)), then) } }
        }
    }

    private func done(_ word: String, _ code: String, _ data: [String], _ then: (String, [String]) -> Void) {
        busy = nil
        switch word {
        case "info":
            guard let i = Info(data) else { break }
            info = i
            edit = i.config
            if id.isEmpty { id = i.id }
        case "networks":
            networks = stride(from: 0, to: data.count - 4, by: 5).map {
                WifiNetwork(name: data[$0], station: data[$0 + 1], secured: data[$0 + 2] == "1", signal: Int(data[$0 + 3]) ?? 0, channel: Int(data[$0 + 4]) ?? 0)
            }
        case "passcode": needsPasscode = true
        case "problem": problem = withoutDot(data.first ?? "")
        default: break
        }
        if word != "passcode" { passcode = code }
        then(word, data)
    }

    func close() {
        closed = true
        worker.async { [self] in link?.close() }
    }
}
