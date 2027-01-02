import Foundation
import Security

/// A device in the list.
final class Device: Identifiable, Codable {
    /// Only for telling the rows of the list apart.
    let row: UUID
    /// From discovery. Empty until a device that was added by address has answered.
    var id = ""
    var ip = ""
    /// The device's own name.
    var name = ""
    /// The user's name for it, if any.
    var nickname = ""
    /// 0 to 3, or -1 to leave the device's own setting alone.
    var quality = -1
    /// The last address typed for waking a computer.
    var mac = ""
    /// Kept apart, in the keychain.
    var passcode: String? {
        didSet { if passcode != oldValue { Keychain.set(passcode, for: row.uuidString) } }
    }
    /// The fields of its latest answer. Empty while it doesn't answer.
    var answer: [String: String] = [:]

    private enum CodingKeys: String, CodingKey { case row, id, ip, name, nickname, quality, mac }

    init(id: String = "", ip: String = "", name: String = "") {
        row = UUID()
        self.id = id
        self.ip = ip
        self.name = name
    }

    init(from d: Decoder) throws {
        let c = try d.container(keyedBy: CodingKeys.self)
        row = try c.decode(UUID.self, forKey: .row)
        id = try c.decode(String.self, forKey: .id)
        ip = try c.decode(String.self, forKey: .ip)
        name = try c.decode(String.self, forKey: .name)
        nickname = try c.decode(String.self, forKey: .nickname)
        quality = try c.decode(Int.self, forKey: .quality)
        mac = try c.decode(String.self, forKey: .mac)
        passcode = Keychain.get(row.uuidString)
    }

    var title: String { [nickname, name, ip].first { !$0.isEmpty } ?? "AURGA" }
    var online: Bool { !answer.isEmpty }
    var canWake: Bool { (Int(answer["flags"] ?? "", radix: 16) ?? 0) & 4 != 0 }
}

enum Theme: String, CaseIterable { case system, light, dark }

/// What touching the picture does.
enum Touch: String, CaseIterable {
    case trackpad, direct, windows, other

    /// Whether the computer gets touches as those of a touchscreen.
    var isScreen: Bool { self == .windows || self == .other }
}

/// What the app remembers.
final class Store: ObservableObject {
    private let saved = UserDefaults.standard

    @Published var devices: [Device] = []
    /// Other addresses and networks to search.
    @Published var places: [String] = [] { didSet { saved.set(places, forKey: "places") } }
    /// The code of the chosen language, or empty to use the system's.
    @Published var language = "" { didSet { saved.set(language, forKey: "language") } }
    @Published var theme = Theme.system { didSet { saved.set(theme.rawValue, forKey: "theme") } }
    @Published var sound = true { didSet { saved.set(sound, forKey: "sound") } }
    @Published var input = true { didSet { saved.set(input, forKey: "input") } }
    @Published var touch = Touch.trackpad { didSet { saved.set(touch.rawValue, forKey: "touch") } }
    @Published var relative = false { didSet { saved.set(relative, forKey: "relative") } }
    /// Percent.
    @Published var speed = 100.0 { didSet { saved.set(speed, forKey: "speed") } }
    @Published var cutBars = true { didSet { saved.set(cutBars, forKey: "cut_bars") } }
    @Published var shape = 0 { didSet { saved.set(shape, forKey: "shape") } }
    @Published var floating = true { didSet { saved.set(floating, forKey: "floating") } }
    @Published var checkUpdates = true { didSet { saved.set(checkUpdates, forKey: "check_updates") } }
    /// The version that the user doesn't want to be asked about, if any.
    var skipUpdate = "" { didSet { saved.set(skipUpdate, forKey: "skip_update") } }
    @Published var log = true {
        didSet {
            saved.set(log, forKey: "log")
            Log.on = log
        }
    }

    /// Names of the picture shapes, and what they are. The first one keeps the shape as it is sent.
    static let shapes = [(mark("As sent"), 0.0), ("16:10", 1.6), ("16:9", 16.0 / 9), ("4:3", 4.0 / 3), ("21:9", 21.0 / 9)]
    static let qualities = [mark("Internet (lowest)"), mark("Streaming"), "HD", mark("Game (highest)")]

    init() {
        func yes(_ key: String, _ usual: Bool) -> Bool { saved.object(forKey: key) as? Bool ?? usual }
        language = saved.string(forKey: "language") ?? ""
        theme = Theme(rawValue: saved.string(forKey: "theme") ?? "") ?? .system
        touch = Touch(rawValue: saved.string(forKey: "touch") ?? "") ?? .trackpad
        sound = yes("sound", true)
        input = yes("input", true)
        relative = yes("relative", false)
        speed = saved.object(forKey: "speed") as? Double ?? 100
        cutBars = yes("cut_bars", true)
        shape = min(max(saved.integer(forKey: "shape"), 0), Store.shapes.count - 1)
        floating = yes("floating", true)
        checkUpdates = yes("check_updates", true)
        skipUpdate = saved.string(forKey: "skip_update") ?? ""
        log = yes("log", true)
        Log.on = log
        places = saved.stringArray(forKey: "places") ?? []
        devices = saved.data(forKey: "devices").flatMap { try? JSONDecoder().decode([Device].self, from: $0) } ?? []
    }

    /// Call it after changing a device.
    func save() {
        objectWillChange.send()
        saved.set(try? JSONEncoder().encode(devices), forKey: "devices")
    }

    func remove(_ d: Device) {
        d.passcode = nil
        devices.removeAll { $0 === d }
        save()
    }

    /// Everything but the devices goes back to how it was at first.
    func reset() {
        places = []
        language = ""
        theme = .system
        touch = .trackpad
        sound = true
        input = true
        relative = false
        speed = 100
        cutBars = true
        shape = 0
        floating = true
        checkUpdates = true
        skipUpdate = ""
        log = true
    }

    /// Takes in the devices that answered a search, in the form that `Core.discover` returns.
    func found(_ lines: [String]) {
        devices.forEach { $0.answer = [:] }
        for line in lines {
            let parts = line.components(separatedBy: "\t")
            var fields: [String: String] = [:]
            for p in parts.dropFirst() {
                let pair = p.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
                fields[pair[0]] = pair.count > 1 ? pair[1] : ""
            }
            let (ip, id) = (parts[0], fields["id"] ?? "")
            let known = devices.first { !id.isEmpty && $0.id == id } ?? devices.first { ($0.id.isEmpty || id.isEmpty) && $0.ip == ip }
            let d = known ?? Device()
            if known == nil { devices.append(d) }
            d.id = id
            d.ip = ip
            d.name = fields["mds"] ?? "AURGA"
            d.answer = fields
        }
        if !lines.isEmpty { save() }
    }
}

/// Keeps passcodes encrypted. They stay on this device, and out of backups to other ones.
enum Keychain {
    private static func query(_ name: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: "passcode", kSecAttrAccount: name]
    }

    static func get(_ name: String) -> String? {
        var q = query(name)
        q[kSecReturnData] = true
        var found: CFTypeRef?
        let status = SecItemCopyMatching(q as CFDictionary, &found)
        if status != errSecSuccess && status != errSecItemNotFound { Log.line("could not read a passcode: \(status)") }
        return (found as? Data).map { String(decoding: $0, as: UTF8.self) }
    }

    static func set(_ text: String?, for name: String) {
        SecItemDelete(query(name) as CFDictionary)
        guard let text else { return }
        var q = query(name)
        q[kSecValueData] = Data(text.utf8)
        q[kSecAttrAccessible] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let status = SecItemAdd(q as CFDictionary, nil)
        if status != errSecSuccess { Log.line("could not save a passcode: \(status)") }
    }
}
