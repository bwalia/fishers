import XCTest

/// The scoring pad and the home screen in the England look: how many taps the
/// quick jobs take, and a picture of each.
///
/// Build with the look on first, or these skip:
///   BRAND_THEME=england node tools/brand/index.mjs generate gullycricket --ios
final class EnglandLookTour: APITourCase {

    private func openPad(dark: Bool = false) throws {
        app.launchArguments += ["-ScoringPadForTests"]
        app.launch()
        XCUIDevice.shared.appearance = dark ? .dark : .light
        XCTAssertTrue(app.navigationBars["LIVE"].waitForExistence(timeout: 60))
        let undo = app.buttons["Undo last ball"]
        try XCTSkipUnless(undo.waitForExistence(timeout: 15), "this build does not have the England look")
    }

    private func score(_ text: String, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(element(containing: text).waitForExistence(timeout: 5), "no \(text) on the board", file: file, line: line)
    }

    func testAnOverOnThePad() throws {
        try openPad()
        score("142/4")
        score("27 from 8 balls")
        capture("pad-light")

        app.buttons["1 run"].tap()
        score("143/4")
        app.buttons["Undo last ball"].tap()
        score("142/4")

        // A wicket: the key, and Out. Bowled and the next batter are filled in.
        app.buttons["Wicket"].tap()
        XCTAssertTrue(app.buttons["Out"].waitForExistence(timeout: 5))
        capture("pad-wicket")
        app.buttons["Out"].tap()
        score("142/5")

        app.buttons["Leg bye"].tap()
        XCTAssertTrue(app.buttons["Add"].waitForExistence(timeout: 5))
        capture("pad-extra")
        app.buttons["Add"].tap()
        score("143/5")
        capture("pad-over-done")

        // The over is done, and the ball that ended it can still come back.
        XCTAssertFalse(app.buttons["4 runs"].isEnabled)
        app.buttons["Undo last ball"].tap()
        score("142/5")
        XCTAssertTrue(app.buttons["4 runs"].isEnabled)

        app.buttons["Back"].tap()
        XCTAssertTrue(app.alerts.buttons["Keep scoring"].waitForExistence(timeout: 5))
        capture("pad-leave")
        app.alerts.buttons["Keep scoring"].tap()
        score("142/5")
    }

    func testThePadAtNight() throws {
        defer { XCUIDevice.shared.appearance = .light }
        try openPad(dark: true)
        capture("pad-dark")
        // A simulator can ignore the switch, and a light picture proves nothing.
        XCTAssertLessThan(try brightnessOfTheScreen(), 0.4, "the screen is not dark")
    }

    /// 0 is black and 1 is white, over the whole screen.
    private func brightnessOfTheScreen() throws -> Double {
        let image = try XCTUnwrap(XCUIScreen.main.screenshot().image.cgImage)
        var pixel = [UInt8](repeating: 0, count: 1)
        let context = try XCTUnwrap(CGContext(
            data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 1,
            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue
        ))
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return Double(pixel[0]) / 255
    }

    func testTheBiggestTextStillLeavesTheKeysOnScreen() throws {
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXL"]
        try openPad()
        for key in ["0 runs", "6 runs", "Wicket", "Leg bye", "Undo last ball"] {
            XCTAssertTrue(app.buttons[key].isHittable, "\(key) is off the screen")
            XCTAssertGreaterThanOrEqual(app.buttons[key].frame.height, 44, key)
        }
        capture("pad-big-text")
    }

    func testHomeAsksOneQuestion() throws {
        try skipWithoutAnAPI()
        let env = ProcessInfo.processInfo.environment
        guard let access = env["FISHERS_ACCESS"], let refresh = env["FISHERS_REFRESH"] else {
            throw XCTSkip("needs FISHERS_ACCESS and FISHERS_REFRESH, a signed-in member with a fixture")
        }
        launch(as: Account(access: access, refresh: refresh, email: ""))
        let playing = app.buttons["Playing"]
        let open = app.buttons["Open the match"]
        // Asked once, of an account that has not been asked.
        let skip = app.buttons["Skip for now"]
        let either = NSPredicate { _, _ in
            if skip.exists { skip.tap() }
            return playing.exists || open.exists
        }
        wait(for: [expectation(for: either, evaluatedWith: nil)], timeout: 40)
        capture(env["FISHERS_SHOT"] ?? "home")
        if open.exists {
            open.tap()
            XCTAssertTrue(app.navigationBars.buttons.firstMatch.waitForExistence(timeout: 10))
            XCTAssertTrue(open.waitForNonExistence(timeout: 10), "the match did not open")
        }
        if playing.exists {
            playing.tap()
            let chosen = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: playing)
            wait(for: [chosen], timeout: 10)
            capture("home-answered")
        }
    }
}
