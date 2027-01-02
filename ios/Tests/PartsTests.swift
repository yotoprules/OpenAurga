import XCTest
@testable import OpenAurga

final class GesturesTests: XCTestCase, GestureTarget {
    private var seen: [String] = []
    private var watching = false
    private var now = 0.0
    private var timers: [(id: Int, at: Double, what: () -> Void)] = []
    private var count = 0
    private lazy var gestures = Gestures(to: self) { [unowned self] after, what in
        self.count += 1
        let id = self.count
        self.timers.append((id, self.now + after, what))
        return { self.timers.removeAll { $0.id == id } }
    }

    var controls: Bool { !watching }
    func touched(x: Double, y: Double) {}
    func moved(x: Double, y: Double, dx: Double, dy: Double, seconds: Double) { seen.append("move \(Int(dx)) \(Int(dy))") }
    func click(_ button: Int) { seen.append("click \(button)") }
    func tapped() { seen.append("tapped") }
    func hold(_ down: Bool) { seen.append("hold \(down)") }
    func scroll(_ steps: Int) { seen.append("scroll \(steps)") }
    func zoom(_ factor: Double, x: Double, y: Double) { seen.append("zoom") }
    func pan(dx: Double, dy: Double) { seen.append("pan \(Int(dx)) \(Int(dy))") }
    func keyboard() { seen.append("keyboard") }
    func menu() { seen.append("menu") }

    private func later(_ ms: Double) {
        now += ms / 1000
        for t in timers where t.at <= now {
            timers.removeAll { $0.id == t.id }
            t.what()
        }
    }

    /// Fingers by number, at these places.
    private func at(_ points: (Double, Double)...) { put(points) }
    private func put(_ points: [(Double, Double)]) {
        gestures.touch(points.enumerated().map { Gestures.Finger(id: $0.offset, x: $0.element.0, y: $0.element.1) }, time: now)
        later(10)
    }

    private func tap(_ fingers: Int) {
        for n in Array(1...fingers) + (0..<fingers).reversed() { put((0..<n).map { (Double($0) * 100, 100) }) }
    }

    func testTapsClick() {
        tap(1)
        tap(1)
        XCTAssertEqual(seen, ["click 1", "click 1"])
    }

    func testTwoFingersRightClickOrOpenTheKeyboard() {
        tap(2)
        XCTAssertTrue(seen.isEmpty)
        later(300)
        XCTAssertEqual(seen, ["click 2"])
        seen = []
        tap(2)
        tap(2)
        later(300)
        XCTAssertEqual(seen, ["keyboard"])
    }

    func testFingersThatLandTogether() {
        at((0, 0), (100, 0), (200, 0))
        at()
        XCTAssertEqual(seen, ["menu"])
        at((0, 0), (100, 0))
        at()
        later(300)
        XCTAssertEqual(seen, ["menu", "click 2"])
    }

    func testThreeFingersOpenTheMenuAlsoWhenTheSystemTakesThemOver() {
        tap(3)
        XCTAssertEqual(seen, ["menu"])
        at((0, 0))
        at((0, 0), (100, 0))
        at((0, 0), (100, 0), (200, 0))
        gestures.cancel()
        XCTAssertEqual(seen, ["menu", "menu"])
        later(1000)
        XCTAssertEqual(seen.count, 2)
    }

    func testOneFingerMovesWithoutLosingTheStart() {
        at((0, 0))
        at((5, 0))
        at((20, 0))
        at((25, 3))
        at()
        XCTAssertEqual(seen, ["move 20 0", "move 5 3"])
    }

    func testHoldingStillAndThenMovingDrags() {
        at((0, 0))
        later(400)
        at((30, 0))
        at()
        XCTAssertEqual(seen, ["hold true", "move 30 0", "hold false"])
    }

    func testADragThatIsTakenOverLetsGo() {
        at((0, 0))
        later(400)
        gestures.cancel()
        XCTAssertEqual(seen, ["hold true", "hold false"])
    }

    func testTwoFingersScrollOrZoom() {
        at((0, 0), (100, 0))
        at((0, 30), (100, 30))
        at((0, 90), (100, 90))
        at()
        XCTAssertTrue(!seen.isEmpty && seen.allSatisfy { $0.hasPrefix("scroll") && !$0.contains("-") }, "\(seen)")
        seen = []
        at((0, 0), (100, 0))
        at((0, 0), (160, 0))
        at((0, 0), (200, 0))
        at()
        XCTAssertTrue(seen.contains("zoom") && !seen.contains { $0.hasPrefix("scroll") || $0.hasPrefix("click") }, "\(seen)")
    }

    func testWhileWatchingAFingerMovesThePicture() {
        watching = true
        at((0, 0))
        at((20, 0))
        later(500)
        at()
        XCTAssertEqual(seen, ["pan 20 0"])
        tap(1)
        XCTAssertEqual(seen, ["pan 20 0", "tapped"])
        seen = []
        // Holding still is neither a tap nor a drag.
        at((0, 0))
        later(1000)
        at()
        XCTAssertTrue(seen.isEmpty)
        at((0, 0), (100, 0))
        at((0, 30), (100, 30))
        at((0, 90), (100, 90))
        at()
        XCTAssertTrue(seen.contains("pan 0 60") && !seen.contains { $0.hasPrefix("scroll") || $0.hasPrefix("click") || $0 == "tapped" }, "\(seen)")
    }
}

final class PartsTests: XCTestCase {
    private func places(_ v: Viewport) -> [Int] { [v.x, v.y, v.w, v.h].map { Int($0.rounded()) } }

    func testTheDesktopFitsItsPlace() {
        var v = Viewport()
        v.shape(16 / 9)
        v.area(width: 2400, height: 1080, visible: 1080)
        XCTAssertEqual(places(v), [240, 0, 1920, 1080])
        v.area(width: 1080, height: 700, visible: 700)
        XCTAssertEqual(places(v), [0, 46, 1080, 608])
    }

    func testZoomingKeepsThePointBelowTheFingers() {
        var v = Viewport()
        v.area(width: 1920, height: 1080, visible: 1080)
        let before = v.toDesktop(500, 300)
        v.zoom(by: 2, atX: 500, atY: 300)
        let after = v.toDesktop(500, 300)
        XCTAssertEqual(before.x, after.x, accuracy: 0.01)
        XCTAssertEqual(before.y, after.y, accuracy: 0.01)
        v.pan(dx: 9999, dy: 9999)
        XCTAssertEqual(v.x, 0, accuracy: 0.01)
        v.zoom(by: 0.01, atX: 0, atY: 0)
        XCTAssertEqual(places(v), [0, 0, 1920, 1080])
    }

    func testThePictureFollowsThePointerAboveTheKeyboard() {
        var v = Viewport()
        v.area(width: 1920, height: 1080, visible: 500)
        v.follow(0.5, 0.95)
        XCTAssertTrue((0...500).contains(v.y + 0.95 * v.h))
    }

    func testTouchReportsHaveTheFormThatTheAurgaPassesOn() {
        let r = TouchReports.windows([.init(id: 0, x: 1, y: 0.5, down: true)], time: 0.005)
        XCTAssertEqual(r.count, 1)
        XCTAssertEqual(r[0].count, 69)
        XCTAssertEqual(Array(r[0].prefix(16)), [3, 4, 1, 64, 255, 15, 255, 15, 255, 7, 255, 7, 40, 0, 40, 0])
        XCTAssertEqual(Array(r[0].suffix(3)), [50, 0, 1])
        XCTAssertEqual(TouchReports.windows([.init(id: 0, x: 1, y: 0.5, down: false)], time: 0.005).count, 2)
        XCTAssertEqual(Array(TouchReports.single(.init(id: 0, x: 0.5, y: 0.5, down: true)).prefix(9)), [3, 16, 33, 124, 41, 54, 31, 0, 8])
    }

    func testATouchscreenCoversTheBlackBarsThatAreCutOff() {
        // A desktop of 1600x900 in a signal of 1600x1200.
        XCTAssertEqual(TouchReports.withBars(0, start: 150, length: 900, whole: 1200), 0.125, accuracy: 1e-6)
        XCTAssertEqual(TouchReports.withBars(1, start: 150, length: 900, whole: 1200), 0.875, accuracy: 1e-6)
        XCTAssertEqual(TouchReports.withBars(0.3, start: 0, length: 0, whole: 0), 0.3, accuracy: 1e-6)
    }

    func testFillsInValues() {
        XCTAssertEqual(filled("{n} of {all}: {rest", ["n": 5, "all": 6]), "5 of 6: {rest")
        XCTAssertEqual(filled("{a}{b}{c}", ["a": "{b}", "b": "x"]), "{b}x{c}")
        XCTAssertEqual(withoutDot("It stopped.。"), "It stopped")
    }

    func testOnlyNewerVersionsWithAnAppForIosCount() {
        func release(_ tag: String, _ files: String...) -> String {
            "{\"tag_name\":\"\(tag)\",\"assets\":[" + files.map { "{\"name\":\"\($0)\"}" }.joined(separator: ",") + "]}"
        }
        let list = Data("[\(release("v0.12.0", "OpenAurga.apk")),\(release("v0.6.0", "OpenAurga.ipa")),\(release("v0.10.0", "OpenAurga.apk", "OpenAurga.ipa")),\(release("odd", "x.ipa"))]".utf8)
        XCTAssertEqual(Net.newest(list, than: "0.5.0"), "0.10.0")
        XCTAssertNil(Net.newest(list, than: "0.10.0"))
        XCTAssertNil(Net.newest(Data("[]".utf8), than: "0.5.0"))
    }
}
