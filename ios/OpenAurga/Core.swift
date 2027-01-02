import Foundation
import OpenAurgaCore

/// The part of the program that is written in Rust. `openaurga.h` says what the functions do.
enum Core {
    /// Texts in the form that the functions take.
    static func packed(_ texts: [String]) -> [UInt8] { texts.flatMap { Array($0.utf8) + [0] } }

    static func data(_ d: OaData) -> Data? {
        guard let bytes = d.bytes else { return nil }
        defer { oa_free(d) }
        return Data(bytes: bytes, count: d.size)
    }

    static func texts(_ d: OaData) -> [String] {
        guard let all = data(d), !all.isEmpty else { return [] }
        return all.dropLast().split(separator: 0, omittingEmptySubsequences: false).map { String(decoding: $0, as: UTF8.self) }
    }

    private static func with<R>(_ texts: [String], _ f: (UnsafePointer<UInt8>, Int) -> R) -> R {
        // The pointer may not be null, and there is always room for one byte.
        let bytes = packed(texts)
        return (bytes + [0]).withUnsafeBufferPointer { f($0.baseAddress!, bytes.count) }
    }

    static func language(_ choice: String, _ locales: [String]) -> [String] { with(locales) { texts(oa_language(choice, $0, $1)) } }
    static func languages() -> [(String, String)] { pairs(texts(oa_languages())) }

    static func discover(_ places: [String]) -> [String] { with(places) { texts(oa_discover($0, $1)) } }
    static func isPlace(_ place: String) -> Bool { oa_is_place(place) }
    static func isMac(_ mac: String) -> Bool { oa_is_mac(mac) }
    static func tidyMac(_ mac: String) -> String { texts(oa_tidy_mac(mac)).first ?? "" }
    static func wake(ip: String, id: String, mac: String) -> String? { texts(oa_wake(ip, id, mac)).first }

    static func problem(_ settings: [String]) -> String? { with(settings) { texts(oa_problem($0, $1)).first } }
    static func joinProblem(_ what: [String]) -> String? { with(what) { texts(oa_join_problem($0, $1)).first } }
    static func regions() -> [String] { texts(oa_regions()) }
    static func advert(_ data: Data) -> String? {
        let bytes = [UInt8](data)
        return texts(oa_advert(bytes, bytes.count)).first
    }
    static func isCommandCharacteristic(_ uuid: String) -> Bool { oa_is_command_characteristic(uuid) }

    static func manage(ip: String, link: BluetoothLink?, passcode: String, what: [String]) -> [String] {
        guard let link else { return with(what) { texts(oa_manage(ip, nil, passcode, $0, $1)) } }
        let context = Unmanaged.passUnretained(link).toOpaque()
        var b = OaBluetooth(context: context, write: { context, piece, size, problem in
            let link = Unmanaged<BluetoothLink>.fromOpaque(context!).takeUnretainedValue()
            guard let wrong = link.write(Data(bytes: piece, count: size)) else { return true }
            let text = [UInt8](wrong.utf8)
            problem.pointee = oa_copy(text, text.count)
            return false
        }, next: { context, wait, piece in
            let link = Unmanaged<BluetoothLink>.fromOpaque(context!).takeUnretainedValue()
            switch link.next(wait: Double(wait) / 1000) {
            case .piece(let data):
                let bytes = [UInt8](data)
                piece.pointee = oa_copy(bytes, bytes.count)
                return 1
            case .nothing: return 0
            case .lost: return -1
            }
        })
        return withExtendedLifetime(link) { with(what) { texts(oa_manage(ip, &b, passcode, $0, $1)) } }
    }

    private final class Source {
        let fetch: (String, String) -> Data?
        let step: (Int, Int) -> Void
        init(fetch: @escaping (String, String) -> Data?, step: @escaping (Int, Int) -> Void) {
            self.fetch = fetch
            self.step = step
        }
    }

    /// Installs the newest firmware, which takes minutes.
    static func updateFirmware(ip: String, passcode: String, fetch: @escaping (String, String) -> Data?, step: @escaping (Int, Int) -> Void) -> [String] {
        let source = Source(fetch: fetch, step: step)
        var f = OaFirmware(context: Unmanaged.passUnretained(source).toOpaque(), fetch: { context, host, path, to in
            let source = Unmanaged<Source>.fromOpaque(context!).takeUnretainedValue()
            guard let data = source.fetch(String(cString: host), String(cString: path)) else { return false }
            to.pointee = data.withUnsafeBytes { oa_copy($0.bindMemory(to: UInt8.self).baseAddress ?? UnsafePointer(bitPattern: 1)!, data.count) }
            return true
        }, step: { context, kind, percent in
            Unmanaged<Source>.fromOpaque(context!).takeUnretainedValue().step(Int(kind), Int(percent))
        })
        return withExtendedLifetime(source) { texts(oa_update_firmware(ip, passcode, &f)) }
    }

    /// Modifiers and the key that types a character.
    static func stroke(for c: Unicode.Scalar) -> (modifiers: Int, key: Int)? {
        let s = oa_stroke_for(c.value)
        return s < 0 ? nil : (Int(s >> 8), Int(s & 0xff))
    }

    static func forgetBars() { oa_forget_bars() }

    static func findBars(luma: UnsafePointer<UInt8>, stride: Int, width: Int, height: Int, black: UInt8) -> Area {
        var a = [Int32](repeating: 0, count: 4)
        oa_find_bars(luma, stride, width, height, black, &a)
        return Area(x: Int(a[0]), y: Int(a[1]), w: Int(a[2]), h: Int(a[3]))
    }
}

/// Part of a picture, in pixels.
struct Area: Equatable {
    var x = 0, y = 0, w = 0, h = 0
}

/// A connection to a device. It stays valid for as long as anything refers to it.
final class Session {
    private let s: OpaquePointer

    init?(ip: String, id: String, passcode: String, sound: Bool, input: Bool, quality: Int) {
        guard let s = oa_start(ip, id, passcode, sound, input, Int32(quality)) else { return nil }
        self.s = s
    }

    deinit { oa_release(s) }

    /// Takes up to a tenth of a second. Everything that waits for something then returns.
    func stop() { oa_stop(s) }

    func setOptions(sound: Bool, input: Bool, quality: Int) { oa_set_options(s, sound, input, Int32(quality)) }

    enum Next<T> {
        case some(T)
        case nothing
        case closed
    }

    /// A word, then what goes with it.
    func nextNews(wait: Int) -> Next<[String]> {
        var d = OaData()
        switch oa_next_news(s, Int32(wait), &d) {
        case 1: return .some((Core.texts(d).first ?? "").components(separatedBy: "\t"))
        case 0: return .nothing
        default: return .closed
        }
    }

    struct Frame {
        /// Empty if the frame came without any. Like in the picture, each unit follows its length in four bytes.
        let sets: Data
        let picture: Data
        let hevc: Bool
    }

    func nextVideo(wait: Int) -> Next<Frame> {
        var f = OaFrame()
        switch oa_next_video(s, Int32(wait), &f) {
        case 1: return .some(Frame(sets: Core.data(f.sets) ?? Data(), picture: Core.data(f.picture) ?? Data(), hevc: f.hevc))
        case 0: return .nothing
        default: return .closed
        }
    }

    func restartVideo() { oa_restart_video(s) }

    enum Sound {
        case data(Int)
        case format(channels: Int, rate: Int)
        case closed
    }

    func nextSound(_ to: inout [UInt8], wait: Int) -> Sound {
        let n = oa_next_sound(s, &to, to.count, Int32(wait))
        if n == -2 {
            var channels: UInt32 = 0, rate: UInt32 = 0
            oa_sound_format(s, &channels, &rate)
            return .format(channels: Int(channels), rate: Int(rate))
        }
        return n < 0 ? .closed : .data(Int(n))
    }

    func key(_ key: Int, down: Bool) { oa_key(s, Int32(key), down) }
    func stroke(_ modifiers: Int, _ key: Int) { oa_stroke(s, Int32(modifiers), Int32(key)) }
    func releaseKeys() { oa_release_keys(s) }
    func mouse(buttons: Int, x: Double, y: Double, wheel: Int) {
        oa_mouse(s, Int32(buttons), Int32((x * 32767).rounded()), Int32((y * 32767).rounded()), Int32(wheel))
    }
    func mouseMove(buttons: Int, dx: Int, dy: Int, wheel: Int) { oa_mouse_move(s, Int32(buttons), Int32(dx), Int32(dy), Int32(wheel)) }
    func report(_ bytes: [UInt8]) { oa_report(s, bytes, bytes.count) }
    func paste(_ text: String) -> Int { Int(oa_paste(s, text)) }
    func restartDevice() { oa_restart_device(s) }
}
