import SwiftUI

/// The club secretary's screen: who is in the club, who runs it, what the
/// assistant is allowed to do, and who still owes money. Payments — bank
/// details, transfers to check — appears for the club's money admins only.
///
/// Everything here was API-only before, which meant appointing a captain took a
/// curl command.
struct ClubAdminView: View {
    let club: Club
    let role: ClubRoleInfo?

    @StateObject private var store: ClubAdminStore
    @StateObject private var money: ClubMoneyStore
    @State private var tab: Tab = .roster
    /// Nil until it loads, and for good on an API from before plans: the
    /// section is only ever extra, so any failure just leaves it out.
    @State private var plan: ClubPlan?
    /// The same rule for card payments: nil on a server from before Stripe
    /// Connect (a 404) or on any failure, and then the row is not there.
    @State private var stripe: ClubStripeStatus?

    enum Tab: String, CaseIterable, Identifiable {
        case roster = "Members"
        case settings = "Policy"
        case fees = "Fees"
        case payments = "Payments"
        var id: String { rawValue }
    }

    /// Payments only once the server has answered the money overview: a 403
    /// there is what says this person does not look after the club's money.
    private var tabs: [Tab] {
        money.overview == nil ? [.roster, .settings, .fees] : Tab.allCases
    }

    /// Open on the add-member sheet — from a new club's welcome.
    var startAdding = false

    init(club: Club, role: ClubRoleInfo?, startAdding: Bool = false) {
        self.club = club
        self.role = role
        self.startAdding = startAdding
        _store = StateObject(wrappedValue: ClubAdminStore(clubId: club.id))
        _money = StateObject(wrappedValue: ClubMoneyStore(clubId: club.id))
    }

    private var isSecretary: Bool { role?.isSecretary ?? false }

    var body: some View {
        VStack(spacing: 0) {
            Picker(tr("View"), selection: $tab) {
                ForEach(tabs) { Text(tr($0.rawValue)).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal)
            .padding(.bottom, 8)

            switch tab {
            case .roster: RosterList(
                store: store, club: club, canManage: isSecretary,
                canInvite: role?.permissions.contains("invite_to_club") ?? false,
                startAdding: startAdding
            )
            case .settings: PolicyForm(store: store, canManage: isSecretary, plan: plan, clubId: club.id, stripe: $stripe)
            case .fees: FeesList(store: store, canChase: role?.isCaptain ?? false)
            case .payments: ClubPaymentsView(store: money)
            }
        }
        .navigationTitle(t("cl.manage_club"))
        .navigationBarTitleDisplayMode(.inline)
        .task { await store.load() }
        .task { await money.load() }
        .task { plan = try? await FishersAPI.clubPlan(clubId: club.id) }
        .task { stripe = try? await FishersAPI.clubStripe(clubId: club.id) }
        .refreshable { await store.load() }
        .alert(tr("Something went wrong"), isPresented: store.errorBinding) {
            Button(t("rest.ok"), role: .cancel) { store.errorMessage = nil }
        } message: {
            Text(store.errorMessage ?? "")
        }
    }
}

// MARK: - Roster

private struct RosterList: View {
    @ObservedObject var store: ClubAdminStore
    let club: Club
    let canManage: Bool
    /// Secretaries and captains: the club's join link is theirs to share.
    let canInvite: Bool
    var startAdding = false

    @State private var isAdding = false
    @State private var pastedLink = ""
    @State private var newIdentifier = ""
    @State private var newRole: ClubRole = .member
    @State private var editing: ClubMemberDetail?
    @State private var confirmFreshLink = false
    @State private var confirmStopLink = false

    var body: some View {
        List {
            if !canManage {
                Section {
                    Label(t("cl.only_secretary_changes_roles"),
                        systemImage: "info.circle"
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
            }
            if canInvite {
                joinLinkSection
            }

            ForEach(ClubRole.rosterOrder, id: \.self) { role in
                let members = store.members.filter { $0.role == role && $0.isActive }
                if !members.isEmpty {
                    Section(role.displayName + (members.count > 1 ? "s" : "")) {
                        ForEach(members) { member in
                            row(member)
                        }
                    }
                }
            }

            let former = store.members.filter { !$0.isActive }
            if !former.isEmpty {
                Section(tr("No longer in the club")) {
                    ForEach(former) { member in
                        Text(member.name).foregroundStyle(.secondary)
                    }
                }
            }

            if store.members.isEmpty && !store.isLoading {
                ContentUnavailableView(
                    "No members yet",
                    systemImage: "person.3",
                    description: Text(t("cl.add_players_by_signup_email"))
                )
            }
        }
        .listStyle(.insetGrouped)
            .fishersList()
        .toolbar {
            if canManage {
                ToolbarItem(placement: .primaryAction) {
                    Button { isAdding = true } label: { Image(systemName: "person.badge.plus") }
                        .accessibilityLabel(tr("Add a member"))
                }
            }
        }
        .sheet(isPresented: $isAdding) { addSheet }
        .task {
            if startAdding, canManage { isAdding = true }
            if canManage { await store.loadJoinLink() }
        }
        .confirmationDialog(t("jl.confirm_new_link"), isPresented: $confirmFreshLink, titleVisibility: .visible) {
            Button(t("jl.new_link")) { Task { await store.makeJoinLink(fresh: true) } }
            Button(t("sc.cancel"), role: .cancel) {}
        }
        .confirmationDialog(t("jl.confirm_turn_off"), isPresented: $confirmStopLink, titleVisibility: .visible) {
            Button(t("jl.turn_off"), role: .destructive) { Task { await store.stopJoinLink() } }
            Button(t("sc.cancel"), role: .cancel) {}
        }
        .sheet(item: $editing) { member in
            RoleSheet(member: member) { choice in
                Task { await store.setRole(member: member, choice: choice) }
            } onRemove: {
                Task { await store.remove(member: member) }
            }
        }
    }

    /// Two targets, because there are two things to do with a name.
    ///
    /// Tapping the person opens their record — everyone can do that. The role
    /// badge is the button that changes it, and only a secretary sees it as a
    /// button. The row used to do nothing at all for anybody who could not
    /// manage the club, which is most of the club.
    private func row(_ member: ClubMemberDetail) -> some View {
        HStack(spacing: 12) {
            NavigationLink {
                PlayerProfileView(userId: member.userId, knownName: member.name)
            } label: {
                HStack(spacing: 10) {
                    AvatarView(name: member.name, urlString: member.avatarUrl, size: 34)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(member.name).font(.subheadline.weight(.medium))
                        if !member.subtitle.isEmpty {
                            Text(member.subtitle).font(.caption2).foregroundStyle(.secondary)
                        }
                        Text(member.contact).font(.caption2).foregroundStyle(.secondary)
                    }
                }
            }
            .accessibilityLabel(t("cl.member_open_profile", vars: ["name": member.name, "role": member.role.displayName]))

            if canManage {
                Button {
                    editing = member
                } label: {
                    RoleBadge(choice: member.roleChoice)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(t("cl.change_role_now", vars: ["name": member.name, "role": member.roleChoice.label]))
            } else {
                RoleBadge(choice: member.roleChoice)
            }
        }
        .frame(minHeight: FishersTheme.minTap)
    }

    /// One link for the whole squad — the website's `ClubJoinLink`. An invite
    /// made for a person is spent by the first one through it, so the link a
    /// secretary drops into the team WhatsApp group let one player in and
    /// told the rest it had been used. This one is never used up.
    private var joinLinkSection: some View {
        Section {
            if let link = store.joinLink,
               let url = link.url(webBase: AppConfig.webBaseURL.absoluteString) {
                ShareLink(item: t("jl.whatsapp_message", vars: [
                    "club": club.name, "brand": Brand.name, "url": url.absoluteString,
                ])) {
                    Label(url.absoluteString, systemImage: "square.and.arrow.up")
                        .font(.footnote)
                        .lineLimit(2)
                }
                Button(t("jl.new_link")) { confirmFreshLink = true }
                Button(t("jl.turn_off"), role: .destructive) { confirmStopLink = true }
            } else {
                Button {
                    Task { await store.makeJoinLink(fresh: false) }
                } label: {
                    Label(t("jl.make_link"), systemImage: "link")
                }
            }
        } header: {
            Text(t("jl.title"))
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text(t("jl.explainer"))
                if let uses = store.joinLink?.uses {
                    Text(t("jl.joined_through_it", count: uses, vars: ["n": uses]))
                }
            }
        }
    }

    private var trimmedIdentifier: String {
        newIdentifier.trimmingCharacters(in: .whitespaces)
    }

    private var addSheet: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(t("cl.email_or_mobile_number"), text: $newIdentifier)
                        .textContentType(.emailAddress)
                        .keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } footer: {
                    Text(t("cl.whatever_they_signed_up_with"))
                }
                Section(tr("Role")) {
                    Picker(tr("Role"), selection: $newRole) {
                        ForEach(ClubRole.appointable, id: \.self) { role in
                            Text(role.displayName).tag(role)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                }
                Section {
                    Button {
                        Task { await store.makeInvite(email: trimmedIdentifier) }
                    } label: {
                        Label(t("cl.make_an_invite_link_instead"), systemImage: "link")
                    }
                    if let invite = store.invite,
                       let url = invite.url(webBase: AppConfig.webBaseURL.absoluteString) {
                        ShareLink(item: url) {
                            Label(url.absoluteString, systemImage: "square.and.arrow.up")
                                .font(.footnote)
                                .lineLimit(2)
                        }
                    }
                } footer: {
                    Text(t("cl.invite_link_explainer", vars: ["brand": Brand.name]))
                }
                Section {
                    TextField(t("rest.paste_the_link_they_sent_you"), text: $pastedLink)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    if let token = SharedPlayerCard.token(in: pastedLink) {
                        NavigationLink {
                            SharedPlayerCardView(token: token, preferredClubId: club.id)
                        } label: {
                            Label(t("cl.open_their_profile"), systemImage: "person.crop.rectangle")
                        }
                    } else if !pastedLink.isEmpty {
                        Text(t("cl.not_a_profile_link", vars: ["brand": Brand.name]))
                            .font(FishersTheme.footnote)
                            .foregroundStyle(FishersTheme.unavailable)
                    }
                } header: {
                    Text(t("cl.got_a_profile_link"))
                } footer: {
                    Text(t("cl.open_card_pick_club_send"))
                }
            }
            .navigationTitle(t("cl.add_a_member"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("sc.cancel")) {
                        isAdding = false
                        store.invite = nil
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("sc.add")) {
                        let identifier = trimmedIdentifier
                        let role = newRole
                        isAdding = false
                        newIdentifier = ""
                        newRole = .member
                        store.invite = nil
                        Task { await store.add(identifier: identifier, role: role) }
                    }
                    .bold()
                    .disabled(trimmedIdentifier.isEmpty)
                }
            }
        }
    }
}

private struct RoleBadge: View {
    let choice: RoleChoice
    private var role: ClubRole { choice.role }

    var body: some View {
        Text(choice.shortLabel)
            .font(.caption2.weight(.bold))
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(colour.opacity(0.16), in: Capsule())
            .foregroundStyle(colour)
    }

    private var colour: Color {
        switch role {
        case .clubAdmin, .superAdmin: return FishersTheme.accent
        case .teamCaptain: return FishersTheme.pitch
        case .teamViceCaptain: return FishersTheme.maybe
        case .member, .guest: return .secondary
        }
    }
}

/// Appointing a captain is the single most consequential thing a secretary
/// does, so it gets a screen that says what each role can do.
private struct RoleSheet: View {
    let member: ClubMemberDetail
    var onSet: (RoleChoice) -> Void
    var onRemove: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var role: RoleChoice
    @State private var confirmRemove = false

    init(
        member: ClubMemberDetail,
        onSet: @escaping (RoleChoice) -> Void,
        onRemove: @escaping () -> Void
    ) {
        self.member = member
        self.onSet = onSet
        self.onRemove = onRemove
        _role = State(initialValue: member.roleChoice)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    ForEach(RoleChoice.appointable) { option in
                        Button {
                            role = option
                        } label: {
                            HStack(alignment: .top, spacing: 12) {
                                Image(systemName: role == option
                                      ? "largecircle.fill.circle" : "circle")
                                    .foregroundStyle(FishersTheme.accent)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(option.label).font(.subheadline.weight(.semibold))
                                    Text(option.responsibilities)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                        }
                        .buttonStyle(.plain)
                    }
                } header: {
                    Text(member.name)
                } footer: {
                    Text(t("cl.must_keep_one_secretary"))
                }

                Section {
                    Button(t("cl.remove_from_the_club_action"), role: .destructive) {
                        confirmRemove = true
                    }
                }
            }
            .navigationTitle(t("cl.role"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("sc.cancel")) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("lc.save")) {
                        onSet(role)
                        dismiss()
                    }
                    .bold()
                    .disabled(role == member.roleChoice)
                }
            }
            .confirmationDialog(
                "Remove \(member.name) from the club?",
                isPresented: $confirmRemove,
                titleVisibility: .visible
            ) {
                Button(t("cl.remove"), role: .destructive) {
                    onRemove()
                    dismiss()
                }
                Button(t("sc.cancel"), role: .cancel) {}
            } message: {
                Text(t("cl.past_record_stays"))
            }
        }
    }
}

// MARK: - Policy

private struct PolicyForm: View {
    @ObservedObject var store: ClubAdminStore
    let canManage: Bool
    let plan: ClubPlan?
    let clubId: UUID
    @Binding var stripe: ClubStripeStatus?

    var body: some View {
        Form {
            // Next to the assistant's setting, because the free runs it counts
            // are the assistant's. Status only: no way to buy, nor a word on
            // where to (App Store 3.1.1).
            if let plan, plan.shows {
                Section {
                    if let status = plan.statusLine { Text(status) }
                    if let assistant = plan.assistantLine {
                        Text(assistant).font(.caption).foregroundStyle(.secondary)
                    }
                } header: {
                    Text(t("plan.title"))
                }
            }

            // Everyone reads the status. Only the secretary (the server's
            // `can_manage`) gets Connect / Finish / Disconnect, which open
            // Stripe's own page in the browser. Players still never pay here.
            // The club's own Stripe key first (the default way), then
            // Connect while the club isn't using a key.
            if let current = stripe {
                if let ownKey = current.ownKey {
                    ClubOwnKeySection(
                        clubId: clubId, ownKey: ownKey, canManage: current.canManage,
                        reload: { stripe = try? await FishersAPI.clubStripe(clubId: clubId) }
                    )
                }
                if current.showsConnect {
                    ClubStripeSection(clubId: clubId, status: current, stripe: $stripe)
                }
            }

            if let settings = store.settings {
                Section {
                    Picker(tr("The assistant"), selection: autonomy) {
                        ForEach(SelectionAutonomy.allCases) { option in
                            Text(option.label).tag(option)
                        }
                    }
                    .pickerStyle(.segmented)
                    Text(autonomy.wrappedValue.blurb)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } header: {
                    Text(t("cl.squad_selection"))
                }

                Section {
                    Stepper(
                        "Ask to reconfirm: \(settings.confirmLeadHours)h before",
                        value: binding(\.confirmLeadHours), in: 0...168, step: 6
                    )
                    Stepper(
                        "Drop the unconfirmed: \(settings.dropLeadHours)h before",
                        value: binding(\.dropLeadHours), in: 0...168, step: 6
                    )
                } header: {
                    Text(t("cl.chasing_the_squad"))
                } footer: {
                    Text(t("cl.reconfirm_then_reserve"))
                }

                Section {
                    Stepper(
                        "First reminder: \(settings.feeChaseAfterHours)h after the game",
                        value: binding(\.feeChaseAfterHours), in: 0...336, step: 6
                    )
                    Stepper(
                        "At most \(settings.feeChaseMaxReminders) reminder\(settings.feeChaseMaxReminders == 1 ? "" : "s")",
                        value: binding(\.feeChaseMaxReminders), in: 0...10
                    )
                } header: {
                    Text(t("lb.match_fees"))
                } footer: {
                    Text(t("cl.then_daily_until_paid"))
                }

                if store.isSaving {
                    Section { HStack { ProgressView(); Text(t("la.saving")) } }
                }
            } else if store.isLoading {
                Section { ProgressView() }
            }
        }
        .disabled(!canManage || store.isSaving)
    }

    private var autonomy: Binding<SelectionAutonomy> {
        Binding(
            get: {
                SelectionAutonomy(rawValue: store.settings?.selectionAutonomy ?? tr("suggest")) ?? .suggest
            },
            set: { new in
                store.mutateSettings { $0.selectionAutonomy = new.rawValue }
            }
        )
    }

    private func binding(_ keyPath: WritableKeyPath<ClubSettings, Int>) -> Binding<Int> {
        Binding(
            get: { store.settings?[keyPath: keyPath] ?? 0 },
            set: { new in store.mutateSettings { $0[keyPath: keyPath] = new } }
        )
    }
}

// MARK: - Fees

private struct FeesList: View {
    @ObservedObject var store: ClubAdminStore
    let canChase: Bool

    var body: some View {
        List {
            if let fees = store.fees {
                Section {
                    LabeledContent(tr("Outstanding")) {
                        Text(String(format: "£%.2f", Double(fees.totalCents) / 100))
                            .font(.headline.monospacedDigit())
                    }
                    LabeledContent(tr("People"), value: "\(fees.count)")
                }
                if fees.owed.isEmpty {
                    Section {
                        Label(t("cl.everyone_has_paid"), systemImage: "checkmark.seal.fill")
                            .foregroundStyle(FishersTheme.available)
                    }
                } else {
                    Section(tr("Who owes")) {
                        ForEach(fees.owed) { fee in
                            VStack(alignment: .leading, spacing: 2) {
                                HStack {
                                    Text(fee.name).font(.subheadline.weight(.medium))
                                    Spacer()
                                    Text(String(format: "£%.2f", Double(fee.amountCents ?? 0) / 100))
                                        .font(.subheadline.monospacedDigit())
                                }
                                Text("\(fee.fixture) · \(fee.startAt.formatted(date: .abbreviated, time: .omitted))")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                if fee.remindersSent > 0 {
                                    Text(t("cl.n_reminders_sent", count: fee.remindersSent, vars: ["n": fee.remindersSent]))
                                        .font(.caption2)
                                        .foregroundStyle(FishersTheme.maybe)
                                }
                            }
                        }
                    }
                    if canChase {
                        Section {
                            Button {
                                Task { await store.chaseFees() }
                            } label: {
                                if store.isChasing {
                                    HStack { ProgressView(); Text(t("fp.sending")) }
                                } else {
                                    Label(t("cl.send_reminders_now"), systemImage: "envelope.badge")
                                }
                            }
                            .disabled(store.isChasing)
                        } footer: {
                            Text(t("cl.scheduler_does_this_itself"))
                        }
                    }
                }
            } else if store.isLoading {
                ProgressView()
            }
        }
        .listStyle(.insetGrouped)
    }
}

// MARK: - Card payments (Stripe Connect)

/// The club's card payments row. Status for everyone; for the secretary, the
/// buttons that set the club's own Stripe account up on Stripe's page.
///
/// The server decides who is the secretary (`can_manage`) and checks it again
/// on every call, so a button drawn by mistake still gets a 403.
private struct ClubStripeSection: View {
    let clubId: UUID
    let status: ClubStripeStatus
    @Binding var stripe: ClubStripeStatus?

    @Environment(\.scenePhase) private var scenePhase
    @State private var onboarding: StripeOnboardingLink?
    @State private var busy = false
    @State private var confirmDisconnect = false
    @State private var failure: String?

    var body: some View {
        Section {
            Text(status.statusLine)
                .foregroundStyle(colour(status.state))
            if status.canManage, status.state == .needsDetails {
                Text(t("cardpay.needs_details_help"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            ForEach(status.secretaryActions, id: \.self) { action in
                button(for: action)
            }
            if busy { ProgressView() }
            if let failure {
                Text(failure).font(.caption).foregroundStyle(.red)
            }
        } header: {
            Text(status.ownKey?.available == true ? t("ownkey.or_connect") : t("stripe.title"))
        } footer: {
            footer
        }
        .disabled(busy)
        .sheet(item: $onboarding, onDismiss: { Task { await refresh() } }) { link in
            SafariView(url: link.url).ignoresSafeArea()
        }
        .confirmationDialog(
            t("cardpay.disconnect_confirm"),
            isPresented: $confirmDisconnect,
            titleVisibility: .visible
        ) {
            Button(t("cardpay.disconnect"), role: .destructive) {
                Task { await disconnect() }
            }
            Button(t("cardpay.keep"), role: .cancel) {}
        }
        // Back from the browser (or from another app): ask Stripe again, so
        // "needs details" turns to "connected" without pulling to refresh.
        .onChange(of: scenePhase) { _, phase in
            if phase == .active, status.canManage, status.state != .notConnected {
                Task { await refresh() }
            }
        }
    }

    @ViewBuilder private var footer: some View {
        if status.canManage, status.platformCards {
            Text(t("cardpay.app_opens_stripe", vars: ["host": PaymentWebsite.host]))
        } else if status.canManage {
            Text(t("cardpay.platform_off"))
        } else {
            Text(t("cardpay.secretary_only"))
        }
    }

    @ViewBuilder private func button(for action: ClubStripeStatus.Action) -> some View {
        switch action {
        case .connect:
            Button(t("cardpay.connect")) { Task { await connect() } }
        case .finishSetup:
            Button(t("cardpay.finish_setup")) { Task { await connect() } }
        case .disconnect:
            Button(t("cardpay.disconnect"), role: .destructive) { confirmDisconnect = true }
        }
    }

    private func connect() async {
        busy = true
        failure = nil
        defer { busy = false }
        do {
            onboarding = try await FishersAPI.connectClubStripe(clubId: clubId)
        } catch {
            failure = t("cardpay.could_not_connect")
        }
    }

    private func refresh() async {
        guard status.canManage else { return }
        if let now = try? await FishersAPI.refreshClubStripe(clubId: clubId) {
            stripe = now
        }
    }

    private func disconnect() async {
        busy = true
        failure = nil
        defer { busy = false }
        do {
            stripe = try await FishersAPI.disconnectClubStripe(clubId: clubId)
        } catch {
            failure = t("cardpay.could_not_disconnect")
        }
    }

    /// The website's green, amber and grey, in the app's own palette: pitch
    /// for connected, the "maybe" amber for a job left to finish, and plain
    /// secondary for nothing set up. The words always say it too.
    private func colour(_ state: ClubStripeStatus.State) -> Color {
        switch state {
        case .connected: return FishersTheme.pitch
        case .needsDetails: return FishersTheme.maybe
        case .notConnected: return .secondary
        }
    }
}

/// The club's own Stripe key (docs/CLUB_OWN_STRIPE_KEY_PLAN.md §7). The
/// secretary pastes a restricted key and confirms with their password, or a
/// code if they have none. The key lives only in the sheet's field until it is
/// sent, and is cleared whatever happens; the app never stores it.
private struct ClubOwnKeySection: View {
    let clubId: UUID
    let ownKey: ClubOwnKey
    let canManage: Bool
    let reload: () async -> Void

    enum Sheet: Identifiable {
        case save, remove
        var id: Int { self == .save ? 0 : 1 }
    }

    @State private var sheet: Sheet?

    var body: some View {
        Section {
            Text(ownKey.statusLine)
                .foregroundStyle(colour)
            if canManage, let hint = ownKey.keyHint {
                Text(t("ownkey.key_hint", vars: ["hint": hint]))
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
            }
            ForEach(ownKey.actions(canManage: canManage), id: \.self) { action in
                switch action {
                case .add: Button(t("ownkey.add")) { sheet = .save }
                case .replace: Button(t("ownkey.replace")) { sheet = .save }
                case .remove: Button(t("ownkey.remove"), role: .destructive) { sheet = .remove }
                }
            }
        } header: {
            Text(t("ownkey.title"))
        } footer: {
            if !ownKey.available {
                Text(t("ownkey.unavailable"))
            } else if !canManage {
                Text(t("ownkey.secretary_only"))
            }
        }
        .sheet(item: $sheet, onDismiss: { Task { await reload() } }) { which in
            OwnKeySheet(clubId: clubId, removing: which == .remove, takes: ownKey.takes)
        }
    }

    private var colour: Color {
        switch ownKey.state {
        case .ok: return FishersTheme.pitch
        case .invalid: return FishersTheme.maybe
        case .notSet: return .secondary
        }
    }
}

private struct OwnKeySheet: View {
    let clubId: UUID
    let removing: Bool
    let takes: String

    @Environment(\.dismiss) private var dismiss
    @State private var key = ""
    @State private var password = ""
    @State private var code = ""
    @State private var useCode = false
    @State private var codeSentTo: String?
    @State private var busy = false
    @State private var failure: String?

    var body: some View {
        NavigationStack {
            Form {
                if removing {
                    Section { Text(t("ownkey.remove_confirm")) }
                } else {
                    Section {
                        SecureField("\(takes)…", text: $key)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .accessibilityIdentifier("own-key-input")
                    } header: {
                        Text(t("ownkey.key_label", vars: ["prefix": takes]))
                    } footer: {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(t("ownkey.step_open"))
                            Text(t("ownkey.step_perms"))
                            Text(t("ownkey.step_none"))
                        }
                    }
                }
                Section {
                    if useCode {
                        Button(codeSentTo == nil ? t("ownkey.send_code") : t("ownkey.send_again")) {
                            Task { await sendCode() }
                        }
                        if let codeSentTo {
                            Text(t("ownkey.code_sent", vars: ["to": codeSentTo]))
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        TextField(t("ownkey.code_label"), text: $code)
                            .keyboardType(.numberPad)
                            .textContentType(.oneTimeCode)
                    } else {
                        SecureField(t("ownkey.password_label"), text: $password)
                            .textContentType(.password)
                            .accessibilityIdentifier("own-key-password")
                    }
                }
                if let failure {
                    Section { Text(failure).foregroundStyle(.red) }
                }
            }
            .navigationTitle(removing ? t("ownkey.remove") : t("ownkey.title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("ownkey.cancel")) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button(removing ? t("ownkey.remove") : t("ownkey.save")) {
                            Task { await submit() }
                        }
                        .disabled(!ready)
                    }
                }
            }
            .interactiveDismissDisabled(busy)
        }
        .onDisappear { key = "" }
    }

    private var ready: Bool {
        (removing || !key.trimmingCharacters(in: .whitespaces).isEmpty)
            && (useCode ? code.count == 6 : !password.isEmpty)
    }

    private func sendCode() async {
        busy = true
        failure = nil
        defer { busy = false }
        do {
            codeSentTo = try await FishersAPI.sendStepUpCode().sentTo
        } catch {
            failure = (error as? APIError)?.friendlyMessage ?? t("ownkey.could_not_send_code")
        }
    }

    private func submit() async {
        busy = true
        failure = nil
        // Never keep the key once it has been sent, whatever the answer.
        defer { busy = false; key = "" }
        do {
            let token = try await FishersAPI.stepUp(
                password: useCode ? nil : password, code: useCode ? code : nil
            ).stepUpToken
            if removing {
                _ = try await FishersAPI.removeClubStripeKey(clubId: clubId, stepUp: token)
            } else {
                _ = try await FishersAPI.saveClubStripeKey(clubId: clubId, key: key, stepUp: token)
            }
            dismiss()
        } catch let error as APIError where error.code == "no_password" {
            useCode = true
            failure = t("ownkey.no_password")
        } catch {
            failure = (error as? APIError)?.friendlyMessage ?? t("ownkey.could_not_save")
        }
    }
}

extension StripeOnboardingLink: Identifiable {
    var id: URL { url }
}
