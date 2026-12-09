import SwiftUI
import SwiftData

extension Notification.Name {
    /// A fixture was edited, called off or deleted from its own screen. Lists
    /// that show fixtures reload. The object is the fixture's id; a deletion
    /// says so in `userInfo["deleted"]`.
    static let fixtureChanged = Notification.Name("fishers.fixtureChanged")
}

struct EventDetailView: View {
    let eventId: UUID
    /// Said once on arrival — "8 sessions scheduled" after a weekly series.
    var notice: String? = nil
    /// From "Who came to Friday nets?": open the ticking once it has loaded.
    var openWhoCame = false

    @Environment(\.modelContext) private var modelContext
    @Environment(\.dismiss) private var dismiss
    @StateObject private var money: EventMoneyStore
    @State private var event: Event?
    @State private var attendees: [AttendeeSummary] = []
    @State private var message: String?
    @State private var board: SelectionBoard?
    @State private var isResponding = false
    @State private var roleInfo: ClubRoleInfo?
    @State private var existingCricket: CricketMatchDTO?
    @State private var hasLocalMatch = false
    @State private var showingCached = false
    /// "Fixture updated." — said at the top, where the edit was started.
    @State private var saved: String?
    @State private var editing = false
    @State private var changingStatus = false
    @State private var confirmingDelete = false
    @State private var deleting = false
    @State private var deleteError: String?

    init(eventId: UUID, notice: String? = nil, openWhoCame: Bool = false) {
        self.eventId = eventId
        self.notice = notice
        self.openWhoCame = openWhoCame
        _money = StateObject(wrappedValue: EventMoneyStore(eventId: eventId))
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                if let notice = saved ?? notice {
                    Label(notice, systemImage: "checkmark.circle.fill")
                        .font(FishersTheme.subhead.weight(.semibold))
                        .foregroundStyle(FishersTheme.available)
                }
                if let event {
                    header(event)
                    if showingCached {
                        Label(t("ev.saved_on_this_phone"), systemImage: "wifi.slash")
                            .font(FishersTheme.footnote)
                            .foregroundStyle(.secondary)
                    }
                    cricketScoringEntry(event)
                    // Nets and training: everyone who comes, nobody picked.
                    if !event.isPractice { selectionCard(event) }
                    if event.isPractice {
                        Text(t("np.are_you_coming")).font(FishersTheme.headline)
                    }
                    rsvpRow
                    EventMoneySection(store: money, event: event, openWhoCame: openWhoCame)
                    // The card payment from before bank transfers, kept for
                    // events the new money section has nothing to say about.
                    if !money.ownsPayment { paymentRow(event) }
                    // A dinner or quiz night sells places rather than asking
                    // who is available.
                    if event.ticketPriceCents != nil || event.eventSubtype == "social" {
                        NavigationLink {
                            EventTicketsView(eventId: eventId, canManage: roleInfo?.isSecretary ?? false)
                        } label: {
                            Label(t("ev.tickets"), systemImage: "ticket")
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 6)
                        }
                        .buttonStyle(.bordered)
                    }
                    attendeesSection
                    // Picking the side, and calling it off from there, is the
                    // captains' and the secretary's.
                    if (event.eventSubtype == "friendly" || event.eventSubtype == "league_match")
                        && managesSquad(event) {
                        NavigationLink {
                            SelectionBoardView(eventId: eventId)
                        } label: {
                            Label(t("ev.selection_board"), systemImage: "person.3.sequence.fill")
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 6)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(FishersTheme.accent)
                    }
                } else {
                    ProgressView()
                }
                if let message {
                    Text(message).font(.footnote).foregroundStyle(.secondary)
                }
            }
            .padding()
        }
        .background(FishersTheme.mist.ignoresSafeArea())
        .overlay(alignment: .top) {
            if let match = existingCricket { MomentsBanner(state: match.state) }
        }
        .navigationTitle(t("ev.event"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .primaryAction) { manageMenu }
        }
        .sheet(isPresented: $editing) {
            if let event {
                EditFixtureSheet(event: event) { updated in
                    self.event = updated
                    OfflineCache.saveEvent(updated)
                    saved = t("fe.saved")
                    NotificationCenter.default.post(name: .fixtureChanged, object: eventId)
                }
            }
        }
        .sheet(isPresented: $changingStatus) {
            FixtureStatusSheet { status, note in
                Task { await changeStatus(status, note: note) }
            }
        }
        .confirmationDialog(t("fe.delete_title"), isPresented: $confirmingDelete, titleVisibility: .visible) {
            Button(t("fe.delete_confirm"), role: .destructive) {
                Task { await deleteFixture() }
            }
            Button(t("fe.cancel"), role: .cancel) {}
        } message: {
            Text(t("fe.delete_body"))
        }
        .alert(
            t("fe.could_not_delete"),
            isPresented: Binding(get: { deleteError != nil }, set: { if !$0 { deleteError = nil } })
        ) {
        } message: {
            Text(deleteError ?? "")
        }
        .task { await load() }
        .task { await money.load() }
        // Every ball, the toss, the result — as the scorer records them.
        .task {
            for await event in LiveStream.shared.events() {
                switch event {
                case .match(let id, _) where id == existingCricket?.id:
                    await reloadMatch()
                case .resync:
                    await reloadMatch()
                default:
                    break
                }
            }
        }
    }

    /// Edit, call off and delete, for the people the server lets use them.
    /// Not from the copy saved on this phone: none of them works offline.
    @ViewBuilder
    private var manageMenu: some View {
        if deleting {
            HStack(spacing: 6) {
                ProgressView()
                Text(t("fe.deleting")).font(FishersTheme.footnote)
            }
        } else if let event, !showingCached, event.canEdit == true || managesSquad(event) {
            Menu {
                if event.canEdit == true {
                    Button {
                        editing = true
                    } label: {
                        Label(t("fe.edit"), systemImage: "pencil")
                    }
                }
                Button {
                    changingStatus = true
                } label: {
                    Label(t("ld.delay_or_call_off"), systemImage: "cloud.rain.fill")
                }
                if event.canEdit == true {
                    Divider()
                    Button(role: .destructive) {
                        confirmingDelete = true
                    } label: {
                        Label(t("fe.delete"), systemImage: "trash")
                    }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .accessibilityLabel(t("sc.more"))
        }
    }

    /// Captains, vice captains and the secretary. A server from before it
    /// said so leaves `can_manage_squad` out, and the club role answers.
    private func managesSquad(_ event: Event) -> Bool {
        event.canManageSquad ?? roleInfo?.role.canManageSelection ?? false
    }

    private func changeStatus(_ status: String, note: String?) async {
        do {
            try await FishersAPI.updateFixtureStatus(eventId: eventId, status: status, note: note)
            await load()
            NotificationCenter.default.post(name: .fixtureChanged, object: eventId)
        } catch {
            message = error.localizedDescription
        }
    }

    /// Gone for good: back to the list, which drops it and says so. A
    /// fixture with money or a result on it is refused with the reason.
    private func deleteFixture() async {
        deleting = true
        defer { deleting = false }
        do {
            try await FishersAPI.deleteEvent(id: eventId)
            NotificationCenter.default.post(name: .fixtureChanged, object: eventId, userInfo: ["deleted": true])
            dismiss()
        } catch {
            deleteError = (error as? APIError)?.friendlyMessage ?? error.localizedDescription
        }
    }

    @ViewBuilder
    private func cricketScoringEntry(_ event: Event) -> some View {
        if isCricketFixture(event) {
            VStack(alignment: .leading, spacing: 12) {
                if let match = existingCricket {
                    CricketScoreSummary(state: match.state)
                    NavigationLink {
                        FollowedScorecardView(match: match)
                    } label: {
                        Label(t("ev.full_scorecard"), systemImage: "list.bullet.rectangle")
                            .font(FishersTheme.subhead)
                    }
                }

                if canScoreThisMatch {
                    NavigationLink {
                        CricketScoringFlowView(
                            event: event,
                            attendees: attendees,
                            canScore: true
                        )
                    } label: {
                        Label(
                            scoringButtonTitle,
                            systemImage: "sportscourt.fill"
                        )
                        .font(FishersTheme.headline)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(FishersTheme.pitch)
                    .accessibilityLabel(scoringButtonTitle)
                } else if existingCricket == nil && !hasLocalMatch {
                    Text(t("ev.who_can_score_this"))
                        .font(FishersTheme.footnote)
                        .foregroundStyle(.secondary)
                }
            }
            .padding()
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.white, in: RoundedRectangle(cornerRadius: 14))
        }
    }

    private func isCricketFixture(_ event: Event) -> Bool {
        event.sport.lowercased() == "cricket"
            && ["friendly", "league_match", "tournament"].contains(event.eventSubtype)
    }

    /// The server is the authority online; offline we honour a cached role or a
    /// match already on this phone.
    private var canScoreThisMatch: Bool {
        if let existing = existingCricket { return existing.canScore }
        if roleInfo?.canScoreMatch == true { return true }
        if hasLocalMatch { return true }
        guard let clubId = event?.clubId else { return false }
        if let cached = OfflineCache.loadRole(clubId: clubId) {
            return cached.canScoreMatch
        }
        return OfflineCache.loadStartableClubs().contains { $0.id == clubId }
    }

    private var scoringButtonTitle: String {
        if hasLocalMatch, existingCricket == nil { return tr("Continue scoring") }
        guard let match = existingCricket else { return tr("Start match") }
        return match.state.status.isFinished ? tr("Reopen scoring") : tr("Continue scoring")
    }

    /// Shown to a player once they are picked: confirm or pull out, well before
    /// the morning of the game.
    @ViewBuilder
    private func selectionCard(_ event: Event) -> some View {
        if let board, let me = myPlace(in: board) {
            VStack(alignment: .leading, spacing: 10) {
                Label(headline(for: me.state), systemImage: icon(for: me.state))
                    .font(.headline)
                    .foregroundStyle(FishersTheme.accent)
                if me.state == .selected || me.state == .confirmed {
                    Text(t("ev.confirm_before_start", vars: ["confirm": board.confirmLeadHours, "drop": board.dropLeadHours]))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                if me.state != .confirmed {
                    HStack {
                        Button(t("ev.im_playing")) { Task { await respond(true) } }
                            .buttonStyle(.borderedProminent)
                            .tint(FishersTheme.available)
                        Button(t("ev.cant_make_it")) { Task { await respond(false) } }
                            .buttonStyle(.bordered)
                    }
                    .disabled(isResponding)
                } else {
                    Label(t("ev.youre_confirmed"), systemImage: "checkmark.seal.fill")
                        .font(.subheadline)
                        .foregroundStyle(FishersTheme.available)
                    Button(t("ev.actually_i_cant_make_it")) { Task { await respond(false) } }
                        .font(.footnote)
                        .buttonStyle(.plain)
                        .foregroundStyle(FishersTheme.unavailable)
                }
            }
            .padding()
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.white, in: RoundedRectangle(cornerRadius: 14))
        }
    }

    private func myPlace(in board: SelectionBoard) -> SelectionCandidate? {
        // The board only carries club members; find the row for this device's user.
        guard let userId = KeychainStore.get("user_id").flatMap(UUID.init(uuidString:)) else {
            return board.candidates.first { $0.state == .selected || $0.state == .confirmed }
        }
        return board.candidates.first { $0.userId == userId }
    }

    private func headline(for state: SelectionState) -> String {
        switch state {
        case .selected: return tr("You're picked")
        case .confirmed: return tr("You're in")
        case .reserve: return tr("You're on standby")
        case .dropped: return tr("Your place went to a reserve")
        case .declined: return tr("You said you can't make it")
        case .notSelected: return tr("Not selected this time")
        case .pool: return tr("You're in the mix")
        }
    }

    private func icon(for state: SelectionState) -> String {
        switch state {
        case .confirmed: return "checkmark.seal.fill"
        case .selected: return "hand.raised.fill"
        case .reserve: return "clock.arrow.circlepath"
        default: return "person.crop.circle"
        }
    }

    private func respond(_ confirming: Bool) async {
        isResponding = true
        defer { isResponding = false }
        do {
            try await FishersAPI.respondToSelection(eventId: eventId, confirming: confirming)
            board = try? await FishersAPI.selectionBoard(eventId: eventId)
            message = confirming ? "Confirmed — see you there." : "Thanks for letting us know."
        } catch {
            message = error.localizedDescription
        }
    }

    private func header(_ event: Event) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(event.title)
                .font(FishersTheme.title)
            Text(t("ev.sport_and_kind", vars: [
                "sport": tr(event.sport.capitalized),
                "kind": Practice.label(event.eventSubtype) ?? tr(event.eventSubtype.replacingOccurrences(of: "_", with: " ")),
            ]))
                .foregroundStyle(FishersTheme.accent)
            Text(event.startAt.formatted(date: .abbreviated, time: .shortened)
                 + " – "
                 + event.endAt.formatted(date: .omitted, time: .shortened))
                .foregroundStyle(.secondary)
            if event.status == "postponed" || event.status == "cancelled" {
                Text(tr(event.status.capitalized))
                    .font(.caption.weight(.bold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(FishersTheme.unavailable.opacity(0.18), in: Capsule())
                    .foregroundStyle(FishersTheme.unavailable)
            }
            if event.isPractice {
                if let week = Practice.weekOf(event.metadata) {
                    Text(week).font(.subheadline).foregroundStyle(.secondary)
                }
                if let note = Practice.note(event.metadata) {
                    Label(note, systemImage: "note.text")
                        .font(.subheadline)
                }
            }
            if let cap = event.capacity {
                Text("Capacity \(attendees.filter { $0.status == .going }.count)/\(cap)")
                    .font(.subheadline)
            }
        }
    }

    private var rsvpRow: some View {
        HStack(spacing: 10) {
            rsvpButton(tr("Going"), .going)
            rsvpButton(tr("Maybe"), .maybe)
            rsvpButton(tr("Can't"), .notGoing)
        }
    }

    private func rsvpButton(_ title: String, _ status: RsvpStatus) -> some View {
        Button(title) {
            Task {
                do {
                    try await FishersAPI.rsvp(eventId: eventId, status: status)
                    message = tr("RSVP updated")
                    await load()
                    await money.load()
                } catch {
                    message = error.localizedDescription
                }
            }
        }
        .buttonStyle(.bordered)
    }

    private func paymentRow(_ event: Event) -> some View {
        Group {
            if let fee = event.feeAmountCents, fee > 0 {
                Button {
                    Task {
                        do {
                            let intent = try await FishersAPI.paymentIntent(eventId: eventId, amountCents: fee)
                            message = t("rest.payment_ready")
                        } catch {
                            message = error.localizedDescription
                        }
                    }
                } label: {
                    Label(t("ev.pay_amount", vars: ["amount": String(format: "£%.2f", Double(fee) / 100)]), systemImage: "creditcard")
                        .frame(maxWidth: .infinity)
                        .padding()
                        .background(FishersTheme.accent)
                        .foregroundStyle(.white)
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                }
            }
        }
    }

    private var attendeesSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(t("ev.attendees"))
                .font(.headline)
            ForEach(attendees) { a in
                HStack {
                    VStack(alignment: .leading) {
                        Text(a.name)
                        if let avail = a.availability {
                            Text("Calendar: \(avail.label)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Text(a.status.rawValue.replacingOccurrences(of: "_", with: " "))
                        .font(.caption.weight(.semibold))
                    if a.paid {
                        Image(systemName: "checkmark.seal.fill")
                            .foregroundStyle(FishersTheme.available)
                    }
                }
                .padding(.vertical, 4)
            }
        }
    }

    private func reloadMatch() async {
        guard let event, event.sport.lowercased() == "cricket",
              let fresh = try? await FishersAPI.cricketMatchForEvent(eventId: eventId)
        else { return }
        existingCricket = fresh
    }

    private func load() async {
        hasLocalMatch = localMatchExists()
        do {
            async let e = FishersAPI.event(id: eventId)
            async let a = FishersAPI.attendees(eventId: eventId)
            (event, attendees) = try await (e, a)
            if let event { OfflineCache.saveEvent(event) }
            if event?.isPractice != true {
                board = try? await FishersAPI.selectionBoard(eventId: eventId)
            }
            showingCached = false
            if let event {
                if let role = try? await FishersAPI.myClubRole(clubId: event.clubId) {
                    roleInfo = role
                    OfflineCache.saveRole(role, clubId: event.clubId)
                }
                if event.sport.lowercased() == "cricket" {
                    existingCricket = try? await FishersAPI.cricketMatchForEvent(eventId: eventId)
                }
            }
            message = nil
        } catch {
            if let cached = OfflineCache.loadEvent(id: eventId) {
                event = cached
                attendees = []
                roleInfo = OfflineCache.loadRole(clubId: cached.clubId)
                showingCached = true
                message = tr("Showing the fixture saved on this phone.")
            } else {
                message = error.localizedDescription
            }
        }
        hasLocalMatch = localMatchExists()
    }

    private func localMatchExists() -> Bool {
        let fixtureId = eventId
        let descriptor = FetchDescriptor<LocalCricketMatch>(
            predicate: #Predicate { $0.eventId == fixtureId }
        )
        return ((try? modelContext.fetch(descriptor)) ?? []).isEmpty == false
    }
}
