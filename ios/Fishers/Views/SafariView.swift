import SafariServices
import SwiftUI

/// A web page in Safari's own view controller, inside the app: the club
/// secretary's Stripe onboarding page (docs/STRIPE_CARD_PAYMENTS_PLAN.md
/// §4.6). Safari's cookies and autofill, our app never sees what is typed,
/// and Done brings the secretary back. Never used for a payment page.
struct SafariView: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> SFSafariViewController {
        let controller = SFSafariViewController(url: url)
        controller.dismissButtonStyle = .done
        return controller
    }

    func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}
