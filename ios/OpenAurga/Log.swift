import Foundation

/// A small text log for finding problems. Never holds passcodes, typed text or pictures.
enum Log {
    private static let most = 1 << 20
    private static let queue = DispatchQueue(label: "log")
    private static let time: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd HH:mm:ss.SSS"
        return f
    }()
    private static var file: FileHandle?

    static var on = true
    static let url = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("openaurga-log.txt")

    static func open() {
        queue.sync {
            let files = FileManager.default
            try? files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            let size = (try? files.attributesOfItem(atPath: url.path)[.size] as? Int) ?? 0
            if size > most { try? files.removeItem(at: url) }
            if !files.fileExists(atPath: url.path) { files.createFile(atPath: url.path, contents: nil) }
            file = try? FileHandle(forWritingTo: url)
            _ = try? file?.seekToEnd()
        }
    }

    static func line(_ text: String) {
        guard on else { return }
        let now = Date()
        queue.async { try? file?.write(contentsOf: Data("\(time.string(from: now)) \(text)\n".utf8)) }
    }

    /// Waits until everything is in the file.
    static func finish() { queue.sync {} }
}
