import Foundation

/// Reports of the two touchscreens that the AURGA can pretend to be.
enum TouchReports {
    struct Finger {
        let id: Int
        let x: Double
        let y: Double
        let down: Bool
    }

    /// A place on the desktop, in 0..1, as a place on the whole screen, whose black bars aren't shown.
    /// Windows takes a touchscreen to cover those too, while a mouse only covers the desktop.
    static func withBars(_ at: Double, start: Int, length: Int, whole: Int) -> Double {
        whole > 0 ? (Double(start) + at * Double(length)) / Double(whole) : at
    }

    private static func put(_ to: inout [UInt8], _ at: Int, _ value: Int) {
        to[at] = UInt8(truncatingIfNeeded: value)
        to[at + 1] = UInt8(truncatingIfNeeded: value >> 8)
    }

    /// Up to four fingers, and the time in seconds. The last one to leave is followed by an empty report,
    /// as from the official app.
    static func windows(_ fingers: [Finger], time: Double) -> [[UInt8]] {
        var empty = [UInt8](repeating: 0, count: 69)
        empty[0] = 3
        empty[1] = 4
        put(&empty, 66, Int(time * 10_000))
        var report = empty
        for (i, f) in fingers.prefix(4).enumerated() {
            let at = 2 + i * 16
            report[at] = f.down ? 1 : 0
            report[at + 1] = UInt8(truncatingIfNeeded: f.id + 64)
            for o in [2, 4] { put(&report, at + o, Int(f.x * 4095)) }
            for o in [6, 8] { put(&report, at + o, Int(f.y * 4095)) }
            for o in [10, 12] { put(&report, at + o, 40) }
        }
        report[68] = UInt8(min(fingers.count, 4))
        return fingers.contains { $0.down } ? [report] : [report, empty]
    }

    static func single(_ f: Finger) -> [UInt8] {
        var report = [UInt8](repeating: 0, count: 13)
        report[0] = 3
        report[1] = 16
        if f.down {
            report[2] = 33
            put(&report, 3, Int(f.x * 21240))
            put(&report, 5, Int(f.y * 15980))
            report[8] = 8
        }
        return report
    }
}
