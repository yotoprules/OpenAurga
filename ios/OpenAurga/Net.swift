import Foundation

struct Trouble: LocalizedError {
    let text: String
    init(_ text: String) { self.text = text }
    var errorDescription: String? { text }
}

/// Finds the local network, and asks websites for version numbers.
enum Net {
    static let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.0.0"
    static let source = URL(string: "https://github.com/yotoprules/OpenAurga")!

    /// The networks this device is on, in the form that `Core.discover` takes. Never the mobile network.
    static func places() -> [String] {
        var first: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&first) == 0 else { return [] }
        defer { freeifaddrs(first) }
        var all: [String] = []
        var next = first
        while let i = next?.pointee {
            next = i.ifa_next
            let name = String(cString: i.ifa_name)
            // Wi-Fi and cable, and this device's own hotspot.
            guard name.hasPrefix("en") || name.hasPrefix("bridge"), let a = i.ifa_addr, a.pointee.sa_family == UInt8(AF_INET) else { continue }
            let bytes = a.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { withUnsafeBytes(of: $0.pointee.sin_addr.s_addr) { [UInt8]($0) } }
            let place = "\(bytes[0]).\(bytes[1]).\(bytes[2]).*"
            if !(bytes[0] == 169 && bytes[1] == 254) && !all.contains(place) { all.append(place) }
        }
        return all
    }

    private static let web: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 15
        c.httpAdditionalHeaders = ["User-Agent": "OpenAurga"]
        return URLSession(configuration: c)
    }()

    private static func fetch(_ address: String, from who: String) async throws -> Data {
        let (data, answer) = try await web.data(from: URL(string: address)!)
        let status = (answer as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw Trouble(t("{who} refused the request (error {status})", ["who": who, "status": status])) }
        return data
    }

    /// The build number of the newest firmware.
    static func newestFirmware() async throws -> Int {
        let text = String(decoding: try await fetch("https://www.aurga.com/fw/latest.txt", from: "aurga.com"), as: UTF8.self)
        guard let n = Int(text.prefix { $0 != "|" }.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            throw Trouble(t("{who} sent something unexpected.", ["who": "aurga.com"]))
        }
        return n
    }

    /// The number of a version newer than this one, or nil.
    static func newerVersion() async throws -> String? {
        newest(try await fetch("https://api.github.com/repos/yotoprules/OpenAurga/releases?per_page=10", from: "GitHub"), than: version)
    }

    /// Compares GitHub's list of releases with the running version. Only releases with an app for iOS count.
    static func newest(_ list: Data, than running: String) -> String? {
        struct Release: Decodable {
            struct File: Decodable { let name: String }
            let tag_name: String
            let assets: [File]
        }
        func numbers(_ version: String) -> [Int]? {
            let n = version.split(separator: ".").map { Int($0) }
            return n.count == 3 && !n.contains(nil) ? n.compactMap { $0 } : nil
        }
        guard let mine = numbers(running), let releases = try? JSONDecoder().decode([Release].self, from: list) else { return nil }
        return releases.filter { $0.assets.contains { $0.name.hasSuffix(".ipa") } }
            .compactMap { numbers($0.tag_name.hasPrefix("v") ? String($0.tag_name.dropFirst()) : $0.tag_name) }
            .filter { mine.lexicographicallyPrecedes($0) }
            .max { $0.lexicographicallyPrecedes($1) }?.map(String.init).joined(separator: ".")
    }

    /// Gets a large file, and waits for it. `progress` gets percent.
    static func fetchLarge(_ address: URL, progress: @escaping (Int) -> Void) -> Data? {
        let done = DispatchSemaphore(value: 0)
        var result: Data?
        let task = web.downloadTask(with: address) { file, answer, error in
            if let file, (answer as? HTTPURLResponse)?.statusCode == 200 { result = try? Data(contentsOf: file) }
            if result == nil { Log.line("download: \(error.map { "\($0)" } ?? "refused")") }
            done.signal()
        }
        let watch = task.progress.observe(\.fractionCompleted) { p, _ in progress(Int(p.fractionCompleted * 100)) }
        task.resume()
        done.wait()
        watch.invalidate()
        return result
    }
}
