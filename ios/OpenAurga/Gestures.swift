import Foundation

/// What fingers on the picture or the trackpad do.
protocol GestureTarget: AnyObject {
    /// False while only watching. One finger then moves a zoomed picture.
    var controls: Bool { get }

    /// A finger was put down here, before it is known what for.
    func touched(x: Double, y: Double)
    func moved(x: Double, y: Double, dx: Double, dy: Double, seconds: Double)
    func click(_ button: Int)

    /// A tap with one finger while `controls` is false.
    func tapped()
    func hold(_ down: Bool)
    /// Turns of a mouse wheel. Up is positive.
    func scroll(_ steps: Int)
    func zoom(_ factor: Double, x: Double, y: Double)
    func pan(dx: Double, dy: Double)
    func keyboard()
    func menu()
}

/// Tells what fingers on the picture or the trackpad mean, in the same way as the Android app:
///
/// - tap: left click, with two fingers right click, with three the menu
/// - tap twice with two fingers: keyboard
/// - move: move the pointer, with two fingers scroll
/// - hold, then move: drag
/// - pinch: zoom
final class Gestures {
    struct Finger {
        let id: Int
        let x: Double
        let y: Double
    }

    /// Runs something after some seconds. Returns a function that calls it off.
    typealias Later = (_ after: Double, _ what: @escaping () -> Void) -> () -> Void

    private enum Doing { case nothing, waiting, moving, holding, two, scrolling, zooming, over }

    static let left = 1
    static let right = 2
    private let holdTime = 0.4
    private let tapTime = 0.5
    /// Three fingers rarely land together.
    private let slowTapTime = 0.8
    private let twiceTime = 0.26
    private let slop = 10.0
    private let wheel = 22.0

    private weak var to: GestureTarget?
    private let later: Later
    private var doing = Doing.nothing
    private var fingers: [Int: Finger] = [:]
    private var start: [Int: Finger] = [:]
    private var began = 0.0
    private var last = 0.0
    private var most = 0
    private var still = true
    private var rest = 0.0
    private var holdTimer: (() -> Void)?
    /// Set for a moment after a tap with two fingers, which may become a double tap.
    private var rightClick: (() -> Void)?

    init(to: GestureTarget, later: @escaping Later) {
        self.to = to
        self.later = later
    }

    /// `now` holds every finger that touches the screen after this event, and `time` is in seconds.
    func touch(_ now: [Finger], time: Double) {
        let before = fingers
        fingers = Dictionary(now.map { ($0.id, $0) }, uniquingKeysWith: { $1 })
        if before.isEmpty {
            if !now.isEmpty { begin(now[0], time) }
        } else if now.isEmpty {
            end(time)
            return
        }
        if before.isEmpty && now.count <= 1 { return }
        if Set(fingers.keys) != Set(before.keys) { changed(before, time) } else { move(before, time) }
        last = time
    }

    /// The system took the touch over, which some devices do with three fingers.
    func cancel() {
        let menu = most == 3 && still && fingers.count == 3
        stop()
        if menu { to?.menu() }
    }

    private func begin(_ f: Finger, _ time: Double) {
        began = time
        last = time
        most = 1
        still = true
        rest = 0
        doing = .waiting
        start = [f.id: f]
        to?.touched(x: f.x, y: f.y)
        guard to?.controls == true else { return }
        holdTimer = later(holdTime) { [weak self] in
            guard let self, self.doing == .waiting, self.still else { return }
            self.doing = .holding
            self.to?.hold(true)
        }
    }

    private func changed(_ before: [Int: Finger], _ time: Double) {
        // Only the fingers that stay count for what comes next.
        start = fingers.reduce(into: [:]) { all, f in all[f.key] = before[f.key] == nil ? f.value : start[f.key] ?? f.value }
        if fingers.count > most {
            most = fingers.count
            stopTimer()
            if doing == .holding {
                to?.hold(false)
                still = false
            }
            doing = most == 2 && doing != .moving ? .two : .over
            if most == 2 && doing == .over && time - began < tapTime {
                // The second finger came down while the first already moved.
                doing = .two
                start = fingers
            }
        } else if doing != .two && doing != .holding {
            doing = .over
        }
    }

    private func move(_ before: [Int: Finger], _ time: Double) {
        if still, fingers.contains(where: { id, f in start[id].map { hypot(f.x - $0.x, f.y - $0.y) > slop } ?? false }) { still = false }
        switch doing {
        case .waiting:
            guard !still else { return }
            stopTimer()
            doing = .moving
            // Catch up with what was held back while this could still have become a tap.
            one(start, time)
        case .moving, .holding:
            one(before, time)
        case .two:
            guard !still, fingers.count == 2 else { return }
            let spread = abs(distance(fingers) - distance(start))
            let (a, b) = (middle(fingers), middle(start))
            let shift = hypot(a.x - b.x, a.y - b.y)
            if spread > slop || shift > slop { doing = spread > shift || to?.controls != true ? .zooming : .scrolling }
        case .scrolling:
            rest += middle(fingers).y - middle(before).y
            let steps = Int(rest / wheel)
            rest -= Double(steps) * wheel
            if steps != 0 { to?.scroll(steps) }
        case .zooming:
            guard fingers.count == 2 else { return }
            let was = distance(before)
            let (a, b) = (middle(before), middle(fingers))
            if was > 1 { to?.zoom(distance(fingers) / was, x: a.x, y: a.y) }
            to?.pan(dx: b.x - a.x, dy: b.y - a.y)
        case .nothing, .over:
            break
        }
    }

    private func one(_ from: [Int: Finger], _ time: Double) {
        guard let f = fingers.values.first, let b = from[f.id] else { return }
        if to?.controls == true {
            to?.moved(x: f.x, y: f.y, dx: f.x - b.x, dy: f.y - b.y, seconds: max(time - last, 0.001))
        } else {
            to?.pan(dx: f.x - b.x, dy: f.y - b.y)
        }
    }

    private func end(_ time: Double) {
        let tap = still && time - began < (most == 1 ? holdTime : most == 2 ? tapTime : slowTapTime)
        let (count, was) = (most, doing)
        if was == .holding { to?.hold(false) }
        let waiting = rightClick
        doing = .nothing
        stop()
        guard tap, was != .holding else { return }
        switch count {
        case 1:
            if to?.controls == true { to?.click(Gestures.left) } else { to?.tapped() }
        case 2:
            if let waiting {
                waiting()
                rightClick = nil
                to?.keyboard()
            } else {
                rightClick = later(twiceTime) { [weak self] in
                    self?.rightClick = nil
                    if self?.to?.controls == true { self?.to?.click(Gestures.right) }
                }
            }
        case 3:
            to?.menu()
        default:
            break
        }
    }

    private func stop() {
        stopTimer()
        if doing == .holding { to?.hold(false) }
        doing = .nothing
        fingers = [:]
        start = [:]
        most = 0
    }

    private func stopTimer() {
        holdTimer?()
        holdTimer = nil
    }

    private func distance(_ of: [Int: Finger]) -> Double {
        let f = of.values.sorted { $0.id < $1.id }
        return f.count < 2 ? 0 : hypot(f[0].x - f[1].x, f[0].y - f[1].y)
    }

    private func middle(_ of: [Int: Finger]) -> (x: Double, y: Double) {
        let n = Double(max(of.count, 1))
        return (of.values.reduce(0) { $0 + $1.x } / n, of.values.reduce(0) { $0 + $1.y } / n)
    }
}
