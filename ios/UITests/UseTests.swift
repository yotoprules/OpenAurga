import XCTest

/// Uses the app with the simulated AURGA of tests/mock_device.py, which tools/ios/build.sh starts on this computer.
final class UseTests: XCTestCase {
    private let app = XCUIApplication()

    override func tearDown() {
        if testRun?.hasSucceeded == false { shoot("failed") }
    }

    override func setUp() {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
    }

    private func open(_ language: String = "en") {
        app.launchArguments = ["-AppleLanguages", "(\(language))"]
        app.launch()
    }

    /// Keeps a picture of the screen in the folder that the environment names.
    private func shoot(_ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["SHOTS"] else { return }
        sleep(1)
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: folder).appendingPathComponent(name + ".png"))
    }

    private func wait(_ e: XCUIElement, _ seconds: Double = 10, line: UInt = #line) -> XCUIElement {
        XCTAssertTrue(e.waitForExistence(timeout: seconds), "\(e) is missing", line: line)
        return e
    }

    func test1AddsAnAurgaAndUsesItsComputer() {
        open()
        wait(app.buttons["Add by address"]).tap()
        let field = wait(app.textFields.firstMatch)
        field.tap()
        field.typeText("127.0.0.1")
        shoot("address")
        app.navigationBars["Add by address"].buttons["Add"].tap()
        XCTAssertTrue(app.staticTexts["Online"].waitForExistence(timeout: 10))
        shoot("devices")

        app.buttons["Connect"].firstMatch.tap()
        let picture = wait(app.otherElements["Picture of the connected computer"])
        shoot("connected")
        let fps = app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'fps'")).firstMatch
        _ = wait(fps)
        sleep(3)
        print("SEEN status:", fps.label)
        shoot("upright")

        // The pointer, with its click.
        let pad = app.otherElements["Trackpad"]
        pad.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5)).press(forDuration: 0.05, thenDragTo: pad.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.5)))
        pad.tap()

        // Typing.
        app.buttons["Keyboard"].firstMatch.tap()
        _ = wait(app.keyboards.firstMatch)
        // New simulators explain their keyboard first.
        let explained = app.buttons["Continue"]
        if explained.waitForExistence(timeout: 2) { explained.tap() }
        shoot("keyboard")
        wait(app.keyboards.keys["a"]).tap()
        app.buttons["Keyboard"].firstMatch.tap()

        // On its side, with the menu.
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(2)
        shoot("full")
        picture.tap(withNumberOfTaps: 1, numberOfTouches: 3)
        let leave = wait(app.buttons["Disconnect"])
        shoot("menu-wide")
        XCUIDevice.shared.orientation = .portrait
        sleep(2)
        shoot("menu")
        leave.tap()
        XCTAssertTrue(app.buttons["Connect"].firstMatch.waitForExistence(timeout: 10))
    }

    func test2ShowsTheOtherPages() {
        open()
        wait(app.buttons["Set up by Bluetooth"]).tap()
        shoot("bluetooth")
        app.tabBars.buttons["Settings"].tap()
        shoot("settings")
        app.tabBars.buttons["Help"].tap()
        shoot("help")
        let licence = app.buttons["Libraries in this app"]
        for _ in 0..<12 where !licence.isHittable { app.swipeUp() }
        licence.tap()
        _ = wait(app.navigationBars["Libraries in this app"])
        shoot("licence")
    }

    func test3Arabic() {
        open("ar")
        _ = wait(app.tabBars.firstMatch)
        shoot("arabic")
    }
}
