import CoreBluetooth
import Foundation

/// The number that marks the AURGA's own data in what it broadcasts.
private let company: [UInt8] = [0x51, 0x53]

/// Searches for AURGA devices nearby. Lives on the main thread.
final class Bluetooth: NSObject, ObservableObject, CBCentralManagerDelegate {
    struct Heard: Identifiable {
        let id: String
        var name: String
        let device: CBPeripheral
        var signal: Int
    }

    @Published private(set) var heard: [Heard] = []
    /// What the user has to change first, or nil.
    @Published private(set) var missing: String?
    /// Whether the app lacks the permission, which the user can give in the system's settings.
    @Published private(set) var forbidden = false

    private var manager: CBCentralManager?

    /// Shows the system's question for the permission the first time.
    func search() {
        heard = []
        if let manager { centralManagerDidUpdateState(manager) } else { manager = CBCentralManager(delegate: self, queue: .main) }
    }

    func stop() { if manager?.state == .poweredOn { manager?.stopScan() } }

    func centralManagerDidUpdateState(_ m: CBCentralManager) {
        forbidden = m.state == .unauthorized
        switch m.state {
        case .poweredOn: missing = nil
        case .poweredOff: missing = t("Bluetooth is turned off.")
        case .unauthorized: missing = t("Allow OpenAurga to use Bluetooth in the system's settings.")
        case .unsupported: missing = t("This device has no Bluetooth that fits the AURGA.")
        default: return
        }
        if let missing { Log.line("bluetooth: \(missing)") }
        if missing == nil { m.scanForPeripherals(withServices: nil, options: [CBCentralManagerScanOptionAllowDuplicatesKey: true]) }
    }

    func centralManager(_ m: CBCentralManager, didDiscover p: CBPeripheral, advertisementData a: [String: Any], rssi: NSNumber) {
        guard let data = a[CBAdvertisementDataManufacturerDataKey] as? Data, data.prefix(2).elementsEqual(company),
              let id = Core.advert(Data(data.dropFirst(2))) else { return }
        let name = a[CBAdvertisementDataLocalNameKey] as? String ?? p.name ?? ""
        if let i = heard.firstIndex(where: { $0.id == id }) {
            // The name can come later than the rest. 127 stands for an unknown strength.
            if !name.isEmpty && heard[i].name != name { heard[i].name = name }
            if rssi.intValue != 127 && abs(heard[i].signal - rssi.intValue) > 5 { heard[i].signal = rssi.intValue }
        } else {
            heard.append(Heard(id: id, name: name, device: p, signal: rssi.intValue))
        }
    }
}

/// A connection to the characteristic that takes the AURGA's commands. Everything here waits, so it needs a
/// thread of its own.
final class BluetoothLink: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    enum Piece {
        case piece(Data)
        case nothing
        case lost
    }

    private enum Event: Equatable { case ready, connected, services, characteristics, notifying, written, failed, lost }

    private let queue = DispatchQueue(label: "bluetooth")
    private let news = NSCondition()
    private var events: [Event] = []
    private var heard: [Data] = []
    private var lost = false
    private var waiting = 0
    private var manager: CBCentralManager!
    private var device: CBPeripheral!
    private var characteristic: CBCharacteristic?

    /// Tries up to three times, because the first connection after a search often fails.
    static func open(_ id: UUID) throws -> BluetoothLink {
        var problem: Error = Trouble("")
        for _ in 0..<3 {
            let l = BluetoothLink()
            do {
                try l.prepare(id)
                return l
            } catch {
                problem = error
                l.close()
                Thread.sleep(forTimeInterval: 0.6)
            }
        }
        throw problem
    }

    private func tell(_ e: Event) {
        news.withLock {
            events.append(e)
            if e == .lost { lost = true }
            news.broadcast()
        }
    }

    /// Waits for one of these steps to be done.
    private func expect(_ step: Event, _ seconds: Double) throws {
        let end = Date(timeIntervalSinceNow: seconds)
        news.lock()
        defer { news.unlock() }
        while true {
            while !events.isEmpty {
                let e = events.removeFirst()
                if e == step { return }
                if e == .lost { throw Trouble(t("the Bluetooth connection was lost")) }
                if e == .failed { throw Trouble(t("the AURGA refused it")) }
            }
            if lost { throw Trouble(t("the Bluetooth connection was lost")) }
            if !news.wait(until: end) { throw Trouble(t("it took too long")) }
        }
    }

    private func prepare(_ id: UUID) throws {
        manager = CBCentralManager(delegate: self, queue: queue)
        try expect(.ready, 5)
        guard let d = manager.retrievePeripherals(withIdentifiers: [id]).first else { throw Trouble(t("the Bluetooth connection was lost")) }
        device = d
        d.delegate = self
        manager.connect(d)
        try expect(.connected, 12)
        d.discoverServices(nil)
        try expect(.services, 12)
        let services = d.services ?? []
        queue.sync { waiting = services.count }
        services.forEach { d.discoverCharacteristics(nil, for: $0) }
        if !services.isEmpty { try expect(.characteristics, 12) }
        guard let c = services.flatMap({ $0.characteristics ?? [] }).first(where: { Core.isCommandCharacteristic($0.uuid.uuidString) && $0.properties.contains(.notify) }) else {
            throw Trouble(t("the device doesn't offer its settings over Bluetooth"))
        }
        characteristic = c
        d.setNotifyValue(true, for: c)
        try expect(.notifying, 5)
    }

    /// Returns once the device has the piece. The result is what went wrong, or nil.
    func write(_ piece: Data) -> String? {
        guard let characteristic else { return t("the Bluetooth connection was lost") }
        news.withLock { events.removeAll { $0 == .written || $0 == .failed } }
        device.writeValue(piece, for: characteristic, type: .withResponse)
        do {
            try expect(.written, 8)
            return nil
        } catch {
            return t("the Bluetooth connection failed: {reason}", ["reason": error.localizedDescription])
        }
    }

    func next(wait: Double) -> Piece {
        let end = Date(timeIntervalSinceNow: wait)
        news.lock()
        defer { news.unlock() }
        while heard.isEmpty {
            if lost { return .lost }
            if !news.wait(until: end) { break }
        }
        return heard.isEmpty ? .nothing : .piece(heard.removeFirst())
    }

    func close() {
        news.withLock { lost = true }
        if let device { manager.cancelPeripheralConnection(device) }
    }

    func centralManagerDidUpdateState(_ m: CBCentralManager) { tell(m.state == .poweredOn ? .ready : .lost) }
    func centralManager(_ m: CBCentralManager, didConnect p: CBPeripheral) { tell(.connected) }
    func centralManager(_ m: CBCentralManager, didFailToConnect p: CBPeripheral, error: Error?) { tell(.lost) }
    func centralManager(_ m: CBCentralManager, didDisconnectPeripheral p: CBPeripheral, error: Error?) { tell(.lost) }
    func peripheral(_ p: CBPeripheral, didDiscoverServices error: Error?) { tell(error == nil ? .services : .failed) }

    func peripheral(_ p: CBPeripheral, didDiscoverCharacteristicsFor s: CBService, error: Error?) {
        waiting -= 1
        if waiting == 0 { tell(.characteristics) }
    }

    // The official app skips this step, so the device may send its answers even if it fails.
    func peripheral(_ p: CBPeripheral, didUpdateNotificationStateFor c: CBCharacteristic, error: Error?) { tell(.notifying) }
    func peripheral(_ p: CBPeripheral, didWriteValueFor c: CBCharacteristic, error: Error?) { tell(error == nil ? .written : .failed) }

    func peripheral(_ p: CBPeripheral, didUpdateValueFor c: CBCharacteristic, error: Error?) {
        guard let data = c.value else { return }
        news.withLock {
            heard.append(data)
            news.broadcast()
        }
    }
}
