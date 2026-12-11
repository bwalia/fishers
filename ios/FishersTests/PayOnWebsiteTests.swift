import XCTest
@testable import Fishers

/// The iPhone app never takes payment, on either brand. Tickets and entry
/// fees are paid on the website; the app only reads whether they are paid.
///
/// The first test is the guard that keeps it that way. A Pay button is easy to
/// put back in one screen and nobody notices until review, so this reads the
/// app's own source for the routes a payment would have to call, the same way
/// `StringsTests` reads it for keys.
final class PayOnWebsiteTests: XCTestCase {
    private var appSources: URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()      // FishersTests
            .deletingLastPathComponent()      // ios
            .appendingPathComponent("Fishers")
    }

    func testNoScreenOrCallTakesPayment() throws {
        // Each is a way to start a payment from the app:
        //   - the ticket and entry-fee pay routes, which open Stripe Checkout,
        //   - the old payment-intent route an in-app card form would need,
        //   - the checkout address those routes answer with,
        //   - the client calls that used to wrap them.
        // `GET /clubs/{id}/pay` is not one of them: it is the bank-transfer
        // screen, which shows the club's account details and takes nothing.
        let forbidden: [(pattern: String, why: String)] = [
            (#"/tickets/[^"]*/pay""#, "POST /tickets/{id}/pay"),
            (#"/pay-entry"#, "POST …/pay-entry"),
            (#"/payments/intent"#, "POST /payments/intent"),
            (#"checkout_url"#, "a Stripe Checkout address"),
            (#"\bpayTicket\b"#, "FishersAPI.payTicket"),
            (#"\bpaymentIntent\("#, "FishersAPI.paymentIntent"),
            (#"\bPaymentIntentDTO\b"#, "PaymentIntentDTO"),
            (#"import\s+Stripe"#, "the Stripe SDK"),
        ]
        let expressions = try forbidden.map { (try NSRegularExpression(pattern: $0.pattern), $0.why) }

        var scanned = 0
        var found: [String] = []
        let files = FileManager.default.enumerator(at: appSources, includingPropertiesForKeys: nil)
        while let url = files?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let source = try String(contentsOf: url, encoding: .utf8)
            scanned += 1
            let range = NSRange(source.startIndex..., in: source)
            for (expression, why) in expressions where expression.firstMatch(in: source, range: range) != nil {
                found.append("\(url.lastPathComponent): \(why)")
            }
        }
        // Reading nothing would pass, so make sure it read the app.
        XCTAssertGreaterThan(scanned, 100, "the app's sources were not found at \(appSources.path)")
        XCTAssertEqual(found, [], "the app must not take payment; pay on the website only")
    }

    /// The note names this brand's website, never the other brand's.
    func testTheNoteNamesThisBrandsWebsite() {
        XCTAssertEqual(PaymentWebsite.host, Brand.domain)
        let body = Strings.t("pay.on_website_body", language: .en, vars: ["host": PaymentWebsite.host])
        XCTAssertTrue(body.contains(Brand.domain), body)
        XCTAssertFalse(body.contains("{"), "a placeholder survived in \(body)")
        XCTAssertEqual(Strings.t("pay.on_website_title", language: .en), "Payment is on the website")
        let punjabi = Strings.t("pay.on_website_title", language: .pa)
        XCTAssertTrue(
            punjabi.unicodeScalars.contains { (0x0A00...0x0A7F).contains($0.value) },
            "\(punjabi) is not in Gurmukhi"
        )
    }

    // MARK: Card payments status (club settings)

    private func decode(_ json: String) throws -> ClubStripeStatus {
        try JSONDecoder().decode(ClubStripeStatus.self, from: Data(json.utf8))
    }

    func testConnectedNamesTheAccount() throws {
        let status = try decode("""
        {"state":"connected","account_name":"Fishers CC","connected_at":"2026-12-01T10:00:00Z",
         "cards_enabled":true,"platform_cards":true,"can_manage":true}
        """)
        XCTAssertEqual(status.state, .connected)
        XCTAssertEqual(status.accountName, "Fishers CC")
        XCTAssertTrue(status.cardsEnabled)
        XCTAssertEqual(status.statusLine, Strings.t(
            "stripe.connected", language: Strings.current, vars: ["name": "Fishers CC"]
        ))
    }

    func testEachStateHasItsOwnLine() throws {
        let details = try decode(#"{"state":"needs_details","account_name":null,"connected_at":null,"cards_enabled":false,"platform_cards":true,"can_manage":false}"#)
        XCTAssertEqual(details.state, .needsDetails)
        XCTAssertEqual(details.statusLine, t("stripe.needs_details"))

        let none = try decode(#"{"state":"not_connected","cards_enabled":false,"platform_cards":false,"can_manage":false}"#)
        XCTAssertEqual(none.state, .notConnected)
        XCTAssertEqual(none.statusLine, t("stripe.not_connected"))

        // Connected but Stripe gave no name: still connected, without a hole
        // in the sentence where the name would go.
        let unnamed = try decode(#"{"state":"connected","account_name":"  "}"#)
        XCTAssertNil(unnamed.accountName)
        XCTAssertEqual(unnamed.statusLine, t("stripe.connected_unnamed"))
    }

    /// Lenient on purpose: a server that renames a state or drops a field
    /// still gives a row, and the cautious one.
    func testAnUnknownOrMissingStateReadsAsNotConnected() throws {
        XCTAssertEqual(try decode(#"{"state":"restricted"}"#).state, .notConnected)
        let empty = try decode("{}")
        XCTAssertEqual(empty.state, .notConnected)
        XCTAssertFalse(empty.canManage)
        XCTAssertFalse(empty.platformCards)
    }
}
