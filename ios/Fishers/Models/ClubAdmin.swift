import Foundation

/// A member as the roster screen needs them: who, what role, how to reach them.
struct ClubMemberDetail: Codable, Identifiable, Equatable {
    let userId: UUID
    var name: String
    /// One of these is absent: people register with an address or a number.
    var email: String?
    var phone: String?
    var role: ClubRole
    /// Captains the side — by role, or a secretary who captains as well.
    /// Absent from an API older than that distinction.
    var isCaptain: Bool?
    var status: String
    var joinedAt: Date
    var positionRole: String?
    var skillLevel: String?
    var avatarUrl: String?

    var id: UUID { userId }

    enum CodingKeys: String, CodingKey {
        case name, email, phone, role, status
        case isCaptain = "is_captain"
        case userId = "user_id"
        case joinedAt = "joined_at"
        case positionRole = "position_role"
        case skillLevel = "skill_level"
        case avatarUrl = "avatar_url"
    }

    var isActive: Bool { status == "active" }

    /// The role as the picker shows it — a secretary may captain too.
    var roleChoice: RoleChoice { RoleChoice(role: role, isCaptain: isCaptain ?? false) }

    /// Whichever way this member can actually be reached.
    var contact: String { email ?? phone ?? tr("No contact details") }

    /// "Batter · Club standard" under the name.
    var subtitle: String {
        [positionRole, skillLevel].compactMap { $0 }.joined(separator: " · ")
    }
}

/// A link that puts whoever follows it into the club, once they have an
/// account. One made for a person is single use; the club's open link is
/// never used up, and `uses` counts who has joined through it.
struct ClubInvite: Codable, Identifiable, Equatable {
    let id: UUID
    let targetType: String
    let targetId: UUID
    let token: String
    var status: String
    var invitedEmail: String?
    var uses: Int?

    enum CodingKeys: String, CodingKey {
        case id, token, status, uses
        case targetType = "target_type"
        case targetId = "target_id"
        case invitedEmail = "invited_email"
    }

    /// The web app resolves this; it is what a secretary actually sends.
    func url(webBase: String) -> URL? {
        URL(string: "\(webBase)/invite/\(token)")
    }
}

/// Something that happened which you need to know about.
struct AppNotification: Codable, Identifiable, Equatable {
    let id: UUID
    let type: String
    /// The text values of the payload. The API sends nulls (`team_name` on a
    /// club invite) and non-strings too, which a plain `[String: String]`
    /// refuses — and one such row used to fail the whole page.
    let payload: [String: String]
    let sentAt: Date
    let readAt: Date?

    enum CodingKeys: String, CodingKey {
        case id, type, payload
        case sentAt = "sent_at"
        case readAt = "read_at"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        type = try c.decode(String.self, forKey: .type)
        sentAt = try c.decode(Date.self, forKey: .sentAt)
        readAt = try c.decodeIfPresent(Date.self, forKey: .readAt)
        let raw = (try? c.decodeIfPresent([String: JSONValue].self, forKey: .payload)) ?? [:]
        payload = raw.compactMapValues { value in
            switch value {
            case .string(let text): return text
            case .number(let n): return n == n.rounded() ? String(Int(n)) : String(n)
            case .bool(let b): return String(b)
            default: return nil
            }
        }
    }

    var isUnread: Bool { readAt == nil }

    /// One line of plain English. A player is not going to read
    /// `match_terms_proposed`. The same words the web uses.
    var line: String {
        let sides = t("cl.sides_v_sides", vars: [
            tr("home"): payload["home_name"] ?? t("cl.a_side"),
            tr("away"): payload["away_name"] ?? t("cl.another_side"),
        ])
        // `type` is what the API sent. It is matched, never translated — a
        // `case tr("invite")` matches in English and never in Punjabi, which
        // is how 31 of these came to fall through to `default`.
        switch type {
        case "match_terms_proposed":
            return t("cl.notif_terms_proposed", vars: ["sides": sides])
        case "match_pick_your_xi":
            return t("cl.notif_pick_your_xi", vars: ["sides": sides])
        case "match_terms_agreed":
            return tr("Both captains have agreed the terms. You can do the toss.")
        case "match_book_handed_over":
            return t("cl.notif_book_handed_over", vars: ["sides": sides])
        case "fixture_scheduled":
            return t("cl.can_you_play_title", vars: ["title": payload["title"] ?? t("cl.a_fixture")])
        case "player_responded":
            return t("cl.notif_player_responded", vars: [
                tr("player"): payload["player"] ?? t("cl.a_player"),
                tr("title"): payload["title"] ?? t("cl.notif_a_fixture_lower"),
            ])
        case "invite":
            let from = payload["inviter"].map { t("cl.notif_inviter", vars: ["name": $0]) } ?? ""
            let club = payload["club_name"] ?? t("cl.notif_a_club")
            if let team = payload["team_name"] {
                return t("cl.notif_wants_you_in_team", vars: ["club": club, "team": team, "from": from])
            }
            if let event = payload["event_title"] {
                return t("cl.notif_youre_invited_event", vars: ["event": event, "from": from])
            }
            return t("cl.notif_wants_you_in_club", vars: ["club": club, "from": from])
        case "profile_nudge":
            let percent = payload["percent"].map { t("cl.notif_percent_there", vars: ["percent": $0]) } ?? ""
            return t("cl.notif_finish_profile", vars: ["percent": percent])
        case "invite_accepted":
            let into = payload["team_name"] ?? payload["event_title"] ?? payload["club_name"] ?? tr("the club")
            return t("cl.notif_accepted_theyre_in", vars: [
                tr("player"): payload["player"] ?? t("cl.a_player"),
                tr("into"): into,
            ])
        default:
            // Money notifications, and any kind this build has never heard
            // of: the server stores the sentence it pushed, so show that.
            // Never the raw type when there are words to show instead.
            return payload["body"] ?? payload["title"] ?? type.replacingOccurrences(of: "_", with: " ")
        }
    }

    /// A bold first line, for the kinds that carry their own title: the
    /// event's name on a bill, "Tom says they paid £15.00" on a claim.
    /// Nil for the kinds `line` already writes in full.
    var heading: String? {
        guard Self.handledKinds.contains(type) == false,
              let title = payload["title"], payload["body"] != nil
        else { return nil }
        return title
    }

    /// The kinds `line` has its own words for.
    private static let handledKinds: Set<String> = [
        "match_terms_proposed", "match_pick_your_xi", "match_terms_agreed", "match_book_handed_over",
        "fixture_scheduled", "player_responded", "invite", "profile_nudge", "invite_accepted",
    ]

    /// Paying the club by bank transfer: who is told what. See §11 of
    /// docs/PAY_BY_BANK_TRANSFER.md.
    static let moneyKinds: Set<String> = [
        "bill_issued", "bill_updated", "bill_cancelled",
        "bill_who_came", "bill_auto_sent", "bill_not_sent",
        "fee_reminder",
        "payment_claimed", "payments_to_check",
        "payment_confirmed", "payment_rejected",
        "payout_details_changed", "payout_details_frozen",
    ]

    /// The club a money notification is about.
    var clubId: UUID? { payload["club_id"].flatMap(UUID.init(uuidString:)) }

    /// Where a tap goes, for a money notification. An `event_id` opens the
    /// event's money section; otherwise a `club_id` opens the pay screen, or
    /// the overview for whoever checks payments.
    var moneyRoute: MoneyRoute? {
        if let eventId, Self.moneyKinds.contains(type) {
            return .event(eventId, whoCame: type == "bill_who_came" || type == "bill_not_sent")
        }
        guard eventId == nil, let clubId else { return nil }
        switch type {
        // Somebody paid for the reader: what's left, if anything, is there.
        case "fee_reminder", "payment_confirmed", "payment_rejected", "paid_for_you":
            return .payScreen(clubId)
        // A pass or a group fee is about the reader's own money (or that of
        // somebody they pay for): their pay screen, whatever their role.
        // `pass_suspended` is the holder's (and their payer's) only.
        case "pass_started", "pass_charge", "pass_behind", "pass_suspended", "pass_cancelled",
             "pass_sessions_left", "pass_price_changed", "collection_issued":
            return .payScreen(clubId)
        // For money admins: somebody's pass paused for late payments.
        case "payment_claimed", "payments_to_check", "payout_details_changed", "payout_details_frozen",
             "pass_suspended_club":
            return .overview(clubId)
        default:
            // A kind this build doesn't know, sent the way money ones are
            // (its own title and body, no link of another sort): let the
            // server decide by answering the overview or not.
            guard payload["body"] != nil, payload["url"] == nil, payload["season"] == nil else { return nil }
            return .overview(clubId)
        }
    }

    /// Which fixture, when there are several against the same side.
    var when: Date? {
        payload["start_at"].flatMap { try? FishersJSONDecoder.make().decode(Date.self, from: Data("\"\($0)\"".utf8)) }
    }

    /// The match this is about, when it is about one.
    var matchId: UUID? { payload["match_id"].flatMap(UUID.init(uuidString:)) }

    /// The fixture a tap should open, when there is one.
    var eventId: UUID? { payload["event_id"].flatMap(UUID.init(uuidString:)) }
}

/// A page of anything the API pages.
struct APIPage<T: Codable>: Codable {
    let items: [T]
    let total: Int
    let page: Int
    let perPage: Int
    let hasMore: Bool

    enum CodingKeys: String, CodingKey {
        case items, total, page
        case perPage = "per_page"
        case hasMore = "has_more"
    }
}

struct NotificationFeed: Codable, Equatable {
    let unread: Int
    let items: [AppNotification]
    /// How many match the current filter, across every page.
    let total: Int
    let page: Int
    let perPage: Int
    let hasMore: Bool
    /// Every kind this person has been sent, so a filter only offers what
    /// would actually match something.
    let kinds: [String]

    enum CodingKeys: String, CodingKey {
        case unread, items, total, page, kinds
        case perPage = "per_page"
        case hasMore = "has_more"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        unread = try c.decodeIfPresent(Int.self, forKey: .unread) ?? 0
        items = try c.decodeIfPresent([AppNotification].self, forKey: .items) ?? []
        // An older API answered with just `unread` and `items`. Defaulting
        // rather than failing means an app already on somebody's phone keeps
        // working against a server that has not been deployed yet.
        total = try c.decodeIfPresent(Int.self, forKey: .total) ?? items.count
        page = try c.decodeIfPresent(Int.self, forKey: .page) ?? 1
        perPage = try c.decodeIfPresent(Int.self, forKey: .perPage) ?? items.count
        hasMore = try c.decodeIfPresent(Bool.self, forKey: .hasMore) ?? false
        kinds = try c.decodeIfPresent([String].self, forKey: .kinds) ?? []
    }
}

/// The knobs a club secretary can turn.
struct ClubSettings: Codable, Equatable {
    /// `off` | `suggest` | `auto_publish`
    var selectionAutonomy: String
    var confirmLeadHours: Int
    var dropLeadHours: Int
    var feeChaseAfterHours: Int
    var feeChaseMaxReminders: Int

    enum CodingKeys: String, CodingKey {
        case selectionAutonomy = "selection_autonomy"
        case confirmLeadHours = "confirm_lead_hours"
        case dropLeadHours = "drop_lead_hours"
        case feeChaseAfterHours = "fee_chase_after_hours"
        case feeChaseMaxReminders = "fee_chase_max_reminders"
    }
}

enum SelectionAutonomy: String, CaseIterable, Identifiable {
    case off, suggest, autoPublish = "auto_publish"

    var id: String { rawValue }

    var label: String {
        switch self {
        case .off: return tr("Off")
        case .suggest: return tr("Suggests")
        case .autoPublish: return tr("Publishes")
        }
    }

    var blurb: String {
        switch self {
        case .off:
            return tr("The assistant does not pick sides. Captains use the ranking instead.")
        case .suggest:
            return tr("The assistant proposes a side; a captain publishes it.")
        case .autoPublish:
            return tr("The assistant names and announces the side on its own.")
        }
    }
}

// MARK: - Club plan

/// `GET /clubs/{id}/plan`, cut down to what the app shows: the status, never
/// a way to buy. App Store rule 3.1.1 keeps subscribing on the website, and
/// the app may not so much as point there — which is why the plan's web
/// strings that say "subscribe" or "billing" are never used here.
struct ClubPlan: Decodable {
    let forSale: Bool
    let isOfficer: Bool
    /// `subscription`, `free_period`, or nil once the club has neither.
    let source: String?
    let freeUntil: Date
    let assistantFreeLeft: Int?
    let freeAssistantRuns: Int
    /// The secretary's only: other officers get nil even when the club pays.
    let subscription: Subscription?

    struct Subscription: Decodable {
        let status: String
        let interval: String?
        let currentPeriodEnd: Date?
        let cancelAtPeriodEnd: Bool

        enum CodingKeys: String, CodingKey {
            case status, interval
            case currentPeriodEnd = "current_period_end"
            case cancelAtPeriodEnd = "cancel_at_period_end"
        }
    }

    enum CodingKeys: String, CodingKey {
        case source, subscription
        case forSale = "for_sale"
        case isOfficer = "is_officer"
        case freeUntil = "free_until"
        case assistantFreeLeft = "assistant_free_left"
        case freeAssistantRuns = "free_assistant_runs"
    }

    /// Ordinary members, and servers that don't sell the plan, see nothing.
    var shows: Bool { forSale && isOfficer }

    /// One line, first match wins. Nil when the club pays but this officer
    /// isn't told the dates: a sentence with a hole in it says less than none.
    var statusLine: String? {
        if subscription?.status == "past_due" { return t("plan.app_past_due") }
        switch source {
        case "subscription":
            guard let sub = subscription, let end = sub.currentPeriodEnd,
                  let interval = sub.interval == "year" ? t("plan.year")
                      : sub.interval == "month" ? t("plan.month") : nil
            else { return nil }
            let vars: [String: CustomStringConvertible] = ["interval": interval, "date": Self.day(end)]
            if sub.cancelAtPeriodEnd { return t("plan.ends", vars: vars) }
            if sub.status == "trialing" { return t("plan.first_payment", vars: vars) }
            return t("plan.renews", vars: vars)
        case "free_period":
            return t("plan.free_until", vars: ["date": Self.day(freeUntil)])
        default:
            return t("plan.app_none")
        }
    }

    var assistantLine: String? {
        assistantFreeLeft.map {
            t("plan.assistant_left", vars: ["left": $0, "total": freeAssistantRuns])
        }
    }

    /// "31 March 2027", in UK time wherever the phone is. The free period ends
    /// at 23:59:59 on 31 March in the UK, and somebody reading it from India at
    /// 4am on 1 April should still be told the date the club was promised.
    /// Gregorian whatever the phone's calendar, as the website says it.
    static func day(_ date: Date) -> String {
        date.formatted(Date.FormatStyle(
            date: .long, time: .omitted,
            locale: Locale(languageCode: .english, languageRegion: .unitedKingdom),
            calendar: Calendar(identifier: .gregorian),
            timeZone: TimeZone(identifier: "Europe/London") ?? .gmt
        ))
    }
}

// MARK: - Card payments (Stripe Connect)

/// `GET /clubs/{id}/stripe`, cut down to what the app shows: whether the
/// club's own Stripe account is connected. Every member reads it. The club
/// secretary (`can_manage`, decided by the server) can also connect, finish
/// setting up and disconnect, in the system browser on Stripe's own page
/// (docs/STRIPE_CARD_PAYMENTS_PLAN.md §4.6). Players never pay in the app.
///
/// Decoded leniently: every field has a default, so a server that adds or
/// drops one still gives a row rather than no row. An unknown `state` reads
/// as not connected, which is the cautious thing to tell a secretary.
struct ClubStripeStatus: Decodable, Equatable {
    enum State: String {
        case notConnected = "not_connected"
        case needsDetails = "needs_details"
        case connected
    }

    let state: State
    let accountName: String?
    /// Kept as the server's text: the app never shows the date, and a date
    /// that fails to parse should not cost the whole row.
    let connectedAt: String?
    let cardsEnabled: Bool
    let platformCards: Bool
    let canManage: Bool
    /// `own_key` | `connect` | `none`: how the club takes cards.
    let mode: String
    /// The club's own Stripe key, the default way. Absent from older servers.
    let ownKey: ClubOwnKey?

    enum CodingKeys: String, CodingKey {
        case state
        case accountName = "account_name"
        case connectedAt = "connected_at"
        case cardsEnabled = "cards_enabled"
        case platformCards = "platform_cards"
        case canManage = "can_manage"
        case mode
        case ownKey = "own_key"
    }

    init(state: State, accountName: String? = nil, connectedAt: String? = nil,
         cardsEnabled: Bool = false, platformCards: Bool = false, canManage: Bool = false,
         mode: String = "none", ownKey: ClubOwnKey? = nil) {
        self.state = state
        self.accountName = accountName
        self.connectedAt = connectedAt
        self.cardsEnabled = cardsEnabled
        self.platformCards = platformCards
        self.canManage = canManage
        self.mode = mode
        self.ownKey = ownKey
    }

    /// Connect is shown only while the club isn't using its own key.
    var showsConnect: Bool { mode != "own_key" }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let raw = (try? c.decodeIfPresent(String.self, forKey: .state)) ?? nil
        state = raw.flatMap(State.init(rawValue:)) ?? .notConnected
        accountName = ((try? c.decodeIfPresent(String.self, forKey: .accountName)) ?? nil)?
            .trimmingCharacters(in: .whitespaces).nilIfEmpty
        connectedAt = (try? c.decodeIfPresent(String.self, forKey: .connectedAt)) ?? nil
        cardsEnabled = ((try? c.decodeIfPresent(Bool.self, forKey: .cardsEnabled)) ?? nil) ?? false
        platformCards = ((try? c.decodeIfPresent(Bool.self, forKey: .platformCards)) ?? nil) ?? false
        canManage = ((try? c.decodeIfPresent(Bool.self, forKey: .canManage)) ?? nil) ?? false
        mode = ((try? c.decodeIfPresent(String.self, forKey: .mode)) ?? nil) ?? "none"
        ownKey = (try? c.decodeIfPresent(ClubOwnKey.self, forKey: .ownKey)) ?? nil
    }

    /// The one line the secretary reads. Connected without a name from
    /// Stripe still says connected, just without naming the account.
    var statusLine: String {
        switch state {
        case .connected:
            if let accountName {
                return t("stripe.connected", vars: ["name": accountName])
            }
            return t("stripe.connected_unnamed")
        case .needsDetails:
            return t("stripe.needs_details")
        case .notConnected:
            return t("stripe.not_connected")
        }
    }
}

extension ClubStripeStatus {
    /// A button the secretary gets in club settings.
    enum Action: Equatable {
        case connect
        case finishSetup
        case disconnect
    }

    /// The buttons to draw: none for anyone the server does not let manage
    /// the club's Stripe (it checks again on every call), and none while this
    /// server takes no cards at all, since connecting would only be refused.
    var secretaryActions: [Action] {
        guard canManage, platformCards else { return [] }
        switch state {
        case .notConnected: return [.connect]
        case .needsDetails: return [.finishSetup, .disconnect]
        case .connected: return [.disconnect]
        }
    }
}

/// The club's own restricted Stripe key, as the server describes it. Never
/// the key: at most its last four, and only to the secretary.
/// See docs/CLUB_OWN_STRIPE_KEY_PLAN.md §7.
struct ClubOwnKey: Decodable, Equatable {
    enum State: String {
        case notSet = "not_set"
        case ok
        case invalid
    }

    /// Whether this server can keep clubs' keys at all (Vault configured).
    let available: Bool
    let state: State
    let accountName: String?
    /// `rk_test_…1234`, for the secretary only.
    let keyHint: String?
    /// `rk_test_` or `rk_live_`: which keys this server takes.
    let takes: String

    enum CodingKeys: String, CodingKey {
        case available, state, takes
        case accountName = "account_name"
        case keyHint = "key_hint"
    }

    init(available: Bool, state: State, accountName: String? = nil,
         keyHint: String? = nil, takes: String = "rk_test_") {
        self.available = available
        self.state = state
        self.accountName = accountName
        self.keyHint = keyHint
        self.takes = takes
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        available = ((try? c.decodeIfPresent(Bool.self, forKey: .available)) ?? nil) ?? false
        let raw = (try? c.decodeIfPresent(String.self, forKey: .state)) ?? nil
        state = raw.flatMap(State.init(rawValue:)) ?? .notSet
        accountName = ((try? c.decodeIfPresent(String.self, forKey: .accountName)) ?? nil)?
            .trimmingCharacters(in: .whitespaces).nilIfEmpty
        keyHint = (try? c.decodeIfPresent(String.self, forKey: .keyHint)) ?? nil
        takes = ((try? c.decodeIfPresent(String.self, forKey: .takes)) ?? nil) ?? "rk_test_"
    }

    var statusLine: String {
        switch state {
        case .ok:
            if let accountName { return t("ownkey.in_use_named", vars: ["name": accountName]) }
            return t("ownkey.in_use")
        case .invalid: return t("ownkey.invalid")
        case .notSet: return t("ownkey.not_set")
        }
    }

    /// What the secretary can do here. Nothing for anyone else (the server
    /// checks again), and nothing where this server keeps no keys.
    enum Action: Equatable { case add, replace, remove }

    func actions(canManage: Bool) -> [Action] {
        guard canManage, available else { return [] }
        return state == .notSet ? [.add] : [.replace, .remove]
    }
}

/// `POST /auth/step-up`: proof the secretary re-entered their password (or a
/// code) in the last ten minutes. Sent as `X-Step-Up`, never stored.
struct StepUpToken: Decodable {
    let stepUpToken: String
    enum CodingKeys: String, CodingKey { case stepUpToken = "step_up_token" }
}

struct StepUpCodeSent: Decodable {
    let sentTo: String
    enum CodingKeys: String, CodingKey { case sentTo = "sent_to" }
}

/// `POST /clubs/{id}/stripe/connect`: Stripe's onboarding page for the club's
/// own account. Single use and short-lived, so one is asked for per tap.
struct StripeOnboardingLink: Decodable, Equatable {
    let url: URL
}

/// Where this brand's players pay and secretaries manage card payments:
/// `gullycricket.app` or `fishers.cloud`, from the brand file rather than a
/// literal, so the Gully Cricket build never sends anyone to Fishers. The bare
/// domain, because it is read rather than tapped.
enum PaymentWebsite {
    static var host: String { Brand.domain }
}
