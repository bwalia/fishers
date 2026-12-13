import Foundation

enum FishersAPI {
    static func myClubRole(clubId: UUID) async throws -> ClubRoleInfo {
        try await NetworkService.shared.request("GET", path: "/clubs/\(clubId.uuidString)/my-role")
    }

    /// Delete this account, which cannot be undone.
    ///
    /// The password is asked for when the account has one, so a live session on
    /// a phone somebody else is holding is not enough to end it. Accounts that
    /// sign in with Google have none and send nil.
    static func deleteAccount(password: String?) async throws {
        struct Body: Encodable { let password: String? }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/me/delete", body: Body(password: password)
        )
    }

    static func inviteToEvent(eventId: UUID, userId: UUID) async throws {
        struct Body: Encodable { let user_id: UUID }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/events/\(eventId.uuidString)/invite",
            body: Body(user_id: userId)
        )
    }

    /// An address or a mobile number — whichever they actually use. Sending
    /// both as nil is rejected by the API, not silently accepted.
    static func signup(
        name: String,
        email: String?,
        phone: String?,
        password: String
    ) async throws -> AuthTokens {
        struct Body: Encodable {
            let name: String
            let email: String?
            let phone: String?
            let password: String
        }
        return try await NetworkService.shared.request(
            "POST", path: "/auth/signup",
            body: Body(name: name, email: email, phone: phone, password: password),
            authorized: false
        )
    }

    static func login(identifier: String, password: String) async throws -> AuthTokens {
        struct Body: Encodable { let identifier, password: String }
        return try await NetworkService.shared.request(
            "POST", path: "/auth/login",
            body: Body(identifier: identifier, password: password),
            authorized: false
        )
    }

    /// Whether Google / Apple buttons should show, and the client ids to use.
    static func googleAuthConfig() async throws -> SocialAuthConfig {
        try await NetworkService.shared.request("GET", path: "/auth/google", authorized: false)
    }

    static func appleAuthConfig() async throws -> SocialAuthConfig {
        try await NetworkService.shared.request("GET", path: "/auth/apple", authorized: false)
    }

    /// Which sports this deployment's pickers should offer. Unauthenticated:
    /// onboarding asks before there is anything to authenticate with.
    static func offeredSports() async throws -> SportsOnOffer {
        try await NetworkService.shared.request("GET", path: "/sports", authorized: false)
    }

    /// Google ID token → Fishers session (sign-in or register).
    static func signInWithGoogle(credential: String) async throws -> SocialSignedIn {
        struct Body: Encodable { let credential: String }
        return try await NetworkService.shared.request(
            "POST", path: "/auth/google",
            body: Body(credential: credential),
            authorized: false
        )
    }

    /// Apple identity token → Fishers session (sign-in or register).
    static func signInWithApple(
        identityToken: String,
        fullName: String?,
        email: String?
    ) async throws -> SocialSignedIn {
        struct Body: Encodable {
            let identity_token: String
            let full_name: String?
            let email: String?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/auth/apple",
            body: Body(identity_token: identityToken, full_name: fullName, email: email),
            authorized: false
        )
    }

    static func me() async throws -> PublicUser {
        try await NetworkService.shared.request("GET", path: "/me")
    }

    // MARK: Onboarding

    /// Only the one field: `PATCH /me` leaves everything it is not sent alone.
    static func setRoleIntent(_ role: RoleIntent) async throws -> PublicUser {
        struct Body: Encodable { let role_intent: String }
        return try await NetworkService.shared.request(
            "PATCH", path: "/me", body: Body(role_intent: role.rawValue)
        )
    }

    static func verificationStatus() async throws -> VerificationStatus {
        try await NetworkService.shared.request("GET", path: "/me/verification")
    }

    static func sendVerificationCode(_ channel: VerificationChannel) async throws -> VerificationSent {
        try await NetworkService.shared.request(
            "POST", path: "/me/verification/\(channel.rawValue)"
        )
    }

    /// Answers with the user, now marked verified.
    static func confirmVerification(_ channel: VerificationChannel, code: String) async throws -> PublicUser {
        struct Body: Encodable { let code: String }
        return try await NetworkService.shared.request(
            "POST", path: "/me/verification/\(channel.rawValue)/confirm", body: Body(code: code)
        )
    }

    /// Invitations addressed to this account, any status.
    static func myInvites() async throws -> [PendingInvite] {
        try await NetworkService.shared.request("GET", path: "/invites/mine")
    }

    /// The link a player sends their secretary. The same token comes back
    /// each time until it is rotated, so asking twice is harmless.
    static func profileShareLink() async throws -> URL {
        let link: ShareLinkToken = try await NetworkService.shared.request(
            "POST", path: "/me/share-link"
        )
        return AppConfig.webBaseURL.appending(path: "p/\(link.token)")
    }

    /// Profile setup and later edits both send the whole profile the app holds.
    static func updateProfile(_ update: ProfileUpdate) async throws -> PublicUser {
        try await NetworkService.shared.request("PATCH", path: "/me", body: update)
    }

    // MARK: Tournaments

    static func fixtureBlocks(clubId: UUID) async throws -> [FixtureBlock] {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/fixture-blocks"
        )
    }

    static func createTournament(
        name: String,
        clubId: UUID,
        kind: String = "tournament"
    ) async throws -> FixtureBlock {
        struct Body: Encodable {
            let name: String
            let club_id: UUID
            let kind: String
        }
        return try await NetworkService.shared.request(
            "POST", path: "/fixture-blocks",
            body: Body(name: name, club_id: clubId, kind: kind)
        )
    }

    static func entrants(blockId: UUID) async throws -> [TournamentEntrant] {
        try await NetworkService.shared.request(
            "GET", path: "/fixture-blocks/\(blockId.uuidString)/entrants"
        )
    }

    static func addEntrants(blockId: UUID, names: [String]) async throws -> [TournamentEntrant] {
        struct NewEntrant: Encodable { let name: String; let seed: Int? }
        struct Body: Encodable { let entrants: [NewEntrant] }
        let entrants = names.enumerated().map { NewEntrant(name: $1, seed: $0 + 1) }
        return try await NetworkService.shared.request(
            "POST", path: "/fixture-blocks/\(blockId.uuidString)/entrants",
            body: Body(entrants: entrants)
        )
    }

    /// Ask a club into a tournament. They answer for themselves — this creates
    /// the invitation, not the entry.
    static func inviteEntrant(
        blockId: UUID,
        clubId: UUID?,
        teamId: UUID? = nil,
        name: String? = nil,
        contactEmail: String? = nil
    ) async throws -> InviteEntrantResult {
        struct Body: Encodable {
            let club_id: UUID?
            let team_id: UUID?
            let name: String?
            let contact_email: String?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/fixture-blocks/\(blockId.uuidString)/invite",
            body: Body(club_id: clubId, team_id: teamId, name: name, contact_email: contactEmail)
        )
    }

    /// Tournaments this club has been asked into and has not answered.
    static func tournamentInvitations(clubId: UUID) async throws -> [EntryInvitation] {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/tournament-invites?pending=true"
        )
    }

    /// Accept or decline on behalf of the invited club.
    static func respondToEntry(
        entrantId: UUID,
        status: EntryStatus
    ) async throws -> TournamentEntrant {
        struct Body: Encodable { let status: String }
        return try await NetworkService.shared.request(
            "POST", path: "/entrants/\(entrantId.uuidString)/respond",
            body: Body(status: status.rawValue)
        )
    }

    static func tournamentSchedule(blockId: UUID) async throws -> [ScheduleRow] {
        try await NetworkService.shared.request(
            "GET", path: "/fixture-blocks/\(blockId.uuidString)/schedule"
        )
    }

    static func standings(blockId: UUID) async throws -> [Standing] {
        try await NetworkService.shared.request(
            "GET", path: "/fixture-blocks/\(blockId.uuidString)/standings"
        )
    }

    /// Lay out the grid: one slot per court per round.
    static func generateSlots(
        blockId: UUID,
        courts: [String],
        firstStart: Date,
        matchMinutes: Int,
        gapMinutes: Int,
        rounds: Int
    ) async throws {
        struct Body: Encodable {
            let courts: [String]
            let first_start: Date
            let match_minutes: Int
            let gap_minutes: Int
            let rounds: Int
            let replace: Bool
        }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/fixture-blocks/\(blockId.uuidString)/slots",
            body: Body(
                courts: courts, first_start: firstStart, match_minutes: matchMinutes,
                gap_minutes: gapMinutes, rounds: rounds, replace: true
            )
        )
    }

    /// `commit: false` previews the fixture list without writing it.
    static func generateSchedule(
        blockId: UUID,
        format: TournamentFormat,
        groupCount: Int?,
        commit: Bool
    ) async throws {
        struct Body: Encodable {
            let format: String
            let group_count: Int?
            let commit: Bool
        }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/fixture-blocks/\(blockId.uuidString)/schedule",
            body: Body(format: format.rawValue, group_count: groupCount, commit: commit)
        )
    }

    static func generateKnockout(blockId: UUID, perGroup: Int, commit: Bool) async throws {
        struct Body: Encodable { let per_group: Int; let commit: Bool }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/fixture-blocks/\(blockId.uuidString)/knockout",
            body: Body(per_group: perGroup, commit: commit)
        )
    }

    static func recordResult(
        eventId: UUID,
        entrants: [(entrantId: UUID, score: Int?, result: String)]
    ) async throws {
        struct Line: Encodable { let entrant_id: UUID; let score: Int?; let result: String }
        struct Body: Encodable { let entrants: [Line] }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/events/\(eventId.uuidString)/result",
            body: Body(entrants: entrants.map { Line(entrant_id: $0.entrantId, score: $0.score, result: $0.result) })
        )
    }

    // MARK: Ticketed events

    static func tickets(eventId: UUID) async throws -> TicketBooking {
        try await NetworkService.shared.request(
            "GET", path: "/events/\(eventId.uuidString)/tickets"
        )
    }

    static func bookTicket(
        eventId: UUID,
        guests: Int,
        guestNames: String?,
        notes: String?
    ) async throws -> EventTicket {
        struct Body: Encodable {
            let guests: Int
            let guest_names: String?
            let notes: String?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/events/\(eventId.uuidString)/tickets",
            body: Body(guests: guests, guest_names: guestNames, notes: notes)
        )
    }

    static func cancelTicket(_ ticketId: UUID) async throws -> EventTicket {
        try await NetworkService.shared.request(
            "POST", path: "/tickets/\(ticketId.uuidString)/cancel"
        )
    }

    // MARK: Selection

    static func selectionBoard(eventId: UUID) async throws -> SelectionBoard {
        try await NetworkService.shared.request(
            "GET", path: "/events/\(eventId.uuidString)/selection"
        )
    }

    /// Deterministic pick — no model, works with no API key on the server.
    static func suggestSquad(eventId: UUID) async throws -> SquadProposal {
        try await NetworkService.shared.request(
            "POST", path: "/events/\(eventId.uuidString)/selection/suggest"
        )
    }

    /// Let the assistant decide the side.
    static func agentSquad(eventId: UUID) async throws -> SquadProposal {
        try await NetworkService.shared.request(
            "POST", path: "/events/\(eventId.uuidString)/selection/agent"
        )
    }

    static func setSquad(
        eventId: UUID,
        selected: [UUID],
        reserves: [UUID],
        announcement: String? = nil,
        publish: Bool
    ) async throws -> SelectionBoard {
        struct Body: Encodable {
            let selected: [UUID]
            let reserves: [UUID]
            let announcement: String?
            let publish: Bool
        }
        return try await NetworkService.shared.request(
            "POST", path: "/events/\(eventId.uuidString)/selection",
            body: Body(selected: selected, reserves: reserves, announcement: announcement, publish: publish)
        )
    }

    /// The player's reconfirmation, a couple of days out.
    static func respondToSelection(eventId: UUID, confirming: Bool) async throws {
        struct Body: Encodable { let confirming: Bool }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/events/\(eventId.uuidString)/selection/respond",
            body: Body(confirming: confirming)
        )
    }

    /// Rain stops play: change the fixture and tell the squad.
    static func updateFixtureStatus(
        eventId: UUID,
        status: String,
        note: String?,
        rescheduledTo: Date? = nil
    ) async throws {
        struct Body: Encodable {
            let status: String
            let note: String?
            let rescheduled_to: Date?
        }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/events/\(eventId.uuidString)/status",
            body: Body(status: status, note: note, rescheduled_to: rescheduledTo)
        )
    }

    static func outstandingFees(clubId: UUID) async throws -> OutstandingFees {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/fees/outstanding"
        )
    }

    static func chaseFees(clubId: UUID) async throws {
        try await NetworkService.shared.requestVoid(
            "POST", path: "/clubs/\(clubId.uuidString)/fees/chase"
        )
    }

    // MARK: Chat

    static func conversations() async throws -> [ConversationSummary] {
        try await NetworkService.shared.request("GET", path: "/conversations")
    }

    static func createConversation(
        title: String,
        clubId: UUID?,
        teamId: UUID? = nil,
        eventId: UUID? = nil
    ) async throws -> Conversation {
        struct Body: Encodable {
            let title: String
            let club_id: UUID?
            let team_id: UUID?
            let event_id: UUID?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/conversations",
            body: Body(title: title, club_id: clubId, team_id: teamId, event_id: eventId)
        )
    }

    static func messages(conversationId: UUID, limit: Int = 50) async throws -> [ChatMessage] {
        try await NetworkService.shared.request(
            "GET", path: "/conversations/\(conversationId.uuidString)/messages?limit=\(limit)"
        )
    }

    static func postMessage(conversationId: UUID, body: String) async throws -> ChatMessage {
        struct Body: Encodable { let body: String }
        return try await NetworkService.shared.request(
            "POST", path: "/conversations/\(conversationId.uuidString)/messages",
            body: Body(body: body)
        )
    }

    static func markRead(conversationId: UUID) async throws {
        struct Body: Encodable { let read_at: Date? }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/conversations/\(conversationId.uuidString)/read",
            body: Body(read_at: Date())
        )
    }

    static func proposals(conversationId: UUID) async throws -> [AgentProposal] {
        try await NetworkService.shared.request(
            "GET", path: "/conversations/\(conversationId.uuidString)/proposals"
        )
    }

    /// Asks the assistant to read the thread and propose what needs doing.
    static func analyseConversation(_ conversationId: UUID) async throws -> AgentAnalysis {
        try await NetworkService.shared.request(
            "POST", path: "/conversations/\(conversationId.uuidString)/agent/analyse"
        )
    }

    static func applyProposal(_ id: UUID) async throws -> AgentProposal {
        try await NetworkService.shared.request(
            "POST", path: "/agent/proposals/\(id.uuidString)/apply"
        )
    }

    static func dismissProposal(_ id: UUID) async throws -> AgentProposal {
        try await NetworkService.shared.request(
            "POST", path: "/agent/proposals/\(id.uuidString)/dismiss"
        )
    }

    // MARK: Man of the match

    /// The club's vote for a fixture. Throws a 404 when the game has not
    /// finished, or finished without a team sheet to vote on.
    static func motmPoll(eventId: UUID) async throws -> MotmPollView {
        try await NetworkService.shared.request(
            "GET", path: "/events/\(eventId.uuidString)/motm"
        )
    }

    static func motmPoll(id: UUID) async throws -> MotmPollView {
        try await NetworkService.shared.request(
            "GET", path: "/motm/polls/\(id.uuidString)"
        )
    }

    /// Vote, or move a vote already cast. The answer carries the tally, which
    /// the API withholds until you have voted.
    static func voteForManOfTheMatch(pollId: UUID, candidate: UUID) async throws -> MotmPollView {
        struct Body: Encodable { let candidate_user_id: UUID }
        return try await NetworkService.shared.request(
            "POST", path: "/motm/polls/\(pollId.uuidString)/vote",
            body: Body(candidate_user_id: candidate)
        )
    }

    static func withdrawManOfTheMatchVote(pollId: UUID) async throws -> MotmPollView {
        try await NetworkService.shared.request(
            "DELETE", path: "/motm/polls/\(pollId.uuidString)/vote"
        )
    }

    /// Captain or secretary: end the vote now rather than waiting it out.
    static func closeManOfTheMatchVote(pollId: UUID) async throws -> MotmPollView {
        try await NetworkService.shared.request(
            "POST", path: "/motm/polls/\(pollId.uuidString)/close"
        )
    }

    // MARK: Push

    static func registerDevice(token: String, platform: String) async throws {
        struct Body: Encodable { let device_token: String; let platform: String }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/notifications/register-device",
            body: Body(device_token: token, platform: platform)
        )
    }

    static func unregisterDevice(token: String) async throws {
        struct Body: Encodable { let device_token: String }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/notifications/unregister-device",
            body: Body(device_token: token)
        )
    }

    // MARK: QR codes and opponents

    static func clubQRCode(clubId: UUID) async throws -> ClubQRCode {
        try await NetworkService.shared.request("GET", path: "/clubs/\(clubId.uuidString)/qr")
    }

    static func teamQRCode(teamId: UUID) async throws -> ClubQRCode {
        try await NetworkService.shared.request("GET", path: "/teams/\(teamId.uuidString)/qr")
    }

    /// Retires the old code immediately.
    static func rotateClubQRCode(clubId: UUID) async throws -> ClubQRCode {
        try await NetworkService.shared.request("POST", path: "/clubs/\(clubId.uuidString)/qr")
    }

    /// Resolve a scanned code — or the whole URL the camera read — to a side.
    static func lookupOpponent(token: String) async throws -> ClubIdentity {
        struct Body: Encodable { let token: String }
        return try await NetworkService.shared.request(
            "POST", path: "/opponents/lookup", body: Body(token: token)
        )
    }

    static func searchOpponents(query: String) async throws -> [ClubIdentity] {
        let escaped = query.addingPercentEncoding(
            withAllowedCharacters: .urlQueryAllowed
        ) ?? query
        return try await NetworkService.shared.request(
            "GET", path: "/opponents/search?q=\(escaped)"
        )
    }

    // MARK: Match officials and the scoring lock

    static func matchOfficials(matchId: UUID) async throws -> [MatchOfficialRow] {
        try await NetworkService.shared.request(
            "GET", path: "/cricket/matches/\(matchId.uuidString)/officials"
        )
    }

    /// Appoint an umpire or a scorer. Either may control the scoring.
    static func appointOfficial(
        matchId: UUID,
        userId: UUID,
        role: String
    ) async throws -> [MatchOfficialRow] {
        struct Body: Encodable { let user_id: UUID; let role: String }
        return try await NetworkService.shared.request(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/officials",
            body: Body(user_id: userId, role: role)
        )
    }

    static func removeOfficial(matchId: UUID, userId: UUID) async throws -> [MatchOfficialRow] {
        try await NetworkService.shared.request(
            "DELETE",
            path: "/cricket/matches/\(matchId.uuidString)/officials/\(userId.uuidString)"
        )
    }

    /// Pass the book on. Only the scorer holding it can.
    static func handOverScoring(matchId: UUID, toUserId: UUID) async throws -> CricketMatchDTO {
        struct Body: Encodable { let to_user_id: UUID }
        return try await NetworkService.shared.request(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/handover",
            body: Body(to_user_id: toUserId)
        )
    }

    static func scorerTrail(matchId: UUID) async throws -> [ScorerHandover] {
        try await NetworkService.shared.request(
            "GET", path: "/cricket/matches/\(matchId.uuidString)/scorer-trail"
        )
    }

    /// A line of colour for one ball, written by the model the API is pointed
    /// at. `line` is nil when none is configured or it said something that did
    /// not match the ball — the line the app writes from the log then stands.
    static func commentary(
        matchId: UUID,
        over: Int,
        ballInOver: Int
    ) async throws -> BallCommentary {
        try await NetworkService.shared.request(
            "POST",
            path: "/cricket/matches/\(matchId.uuidString)/commentary",
            body: CommentaryRequest(over: over, ballInOver: ballInOver)
        )
    }

    /// Who each captain has to pick from: the fixture's squad for the home
    /// side, the opposing club's members when they are a Fishers club.
    static func squads(matchId: UUID) async throws -> MatchSquads {
        try await NetworkService.shared.request(
            "GET", path: "/cricket/matches/\(matchId.uuidString)/squad"
        )
    }

    /// The match as the server sees it — including which side this caller
    /// plays for and what they are allowed to act for.
    static func match(matchId: UUID) async throws -> CricketMatchDTO {
        try await NetworkService.shared.request(
            "GET", path: "/cricket/matches/\(matchId.uuidString)"
        )
    }

    /// A captain puts terms on the table, for their *own* side.
    ///
    /// The server refuses a proposal made on behalf of the opposition: that
    /// signed for a club which had not seen the terms and left them nothing to
    /// accept. The opposition is asked, and agrees separately.
    static func proposeTerms(
        matchId: UUID,
        conditions: MatchConditions,
        side: MatchSide,
        captainName: String
    ) async throws -> CricketMatchDTO {
        struct Body: Encodable {
            let conditions: MatchConditions
            let by: String
            let by_name: String
        }
        return try await NetworkService.shared.request(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/propose",
            body: Body(conditions: conditions, by: side.rawValue, by_name: captainName)
        )
    }

    /// Rain, bad light, ground unfit. The scorecard survives and the match
    /// goes down as no result — which is not the same as deleting it.
    static func abandonMatch(matchId: UUID, reason: String) async throws -> CricketMatchDTO {
        struct Body: Encodable { let reason: String }
        return try await NetworkService.shared.request(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/abandon",
            body: Body(reason: reason)
        )
    }

    /// Only a match nobody has scored a ball in — that one was a mistake.
    static func deleteMatch(matchId: UUID) async throws {
        try await NetworkService.shared.requestVoid(
            "DELETE", path: "/cricket/matches/\(matchId.uuidString)"
        )
    }

    /// A captain accepts the terms. A separate door from the scoring lock, so
    /// the visiting captain can agree from their own phone — they will never
    /// have scoring rights in the home club.
    static func agreeTerms(
        matchId: UUID,
        side: MatchSide,
        captainName: String
    ) async throws {
        struct Body: Encodable {
            let side: String
            let captain_name: String
        }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/agree",
            body: Body(side: side.rawValue, captain_name: captainName)
        )
    }

    // MARK: Notifications

    /// What is waiting for you. Push is still an APNs stub, so reading these
    /// back on open is the only delivery that actually works.
    /// One page of notifications, filtered server-side.
    ///
    /// The filtering and paging happen in the database: a club generates
    /// thousands of these over a season, and pulling the lot down to a phone
    /// to slice twenty out of them is exactly what a mobile connection is
    /// worst at.
    static func notifications(
        page: Int = 1,
        perPage: Int = 20,
        kind: String? = nil,
        unreadOnly: Bool = false,
        search: String? = nil
    ) async throws -> NotificationFeed {
        var query = [
            URLQueryItem(name: "page", value: String(page)),
            URLQueryItem(name: "per_page", value: String(perPage)),
        ]
        if let kind, !kind.isEmpty { query.append(.init(name: "kind", value: kind)) }
        if unreadOnly { query.append(.init(name: "unread", value: "true")) }
        // The server refuses one character; asking is a wasted round trip.
        if let search, search.trimmingCharacters(in: .whitespaces).count >= 2 {
            query.append(.init(name: "q", value: search.trimmingCharacters(in: .whitespaces)))
        }
        var components = URLComponents()
        components.queryItems = query
        let suffix = components.percentEncodedQuery.map { "?\($0)" } ?? ""
        return try await NetworkService.shared.request("GET", path: "/notifications\(suffix)")
    }

    /// Another player, as their club-mates may see them. No contact details:
    /// the server does not send them, on purpose.
    static func teammate(_ userId: UUID) async throws -> TeammateProfile {
        try await NetworkService.shared.request("GET", path: "/users/\(userId.uuidString)")
    }

    static func playerSeasons(_ userId: UUID) async throws -> [PlayerSeasonStats] {
        try await NetworkService.shared.request(
            "GET", path: "/users/\(userId.uuidString)/stats"
        )
    }

    static func playerAchievements(_ userId: UUID) async throws -> [UserAchievement] {
        try await NetworkService.shared.request(
            "GET", path: "/users/\(userId.uuidString)/achievements"
        )
    }

    /// One notification, or every unread one when `id` is nil.
    static func markNotificationRead(id: UUID?) async throws {
        struct Body: Encodable { let id: UUID? }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/notifications/read", body: Body(id: id)
        )
    }

    /// Name one side. A separate door from the scoring log: a captain does this
    /// from their own phone without taking the book off whoever is scoring.
    static func submitXi(
        matchId: UUID,
        side: MatchSide,
        players: [MatchPlayer],
        captainId: UUID?,
        keeperId: UUID?
    ) async throws -> CricketMatchDTO {
        try await NetworkService.shared.request(
            "POST",
            path: "/cricket/matches/\(matchId.uuidString)/xi",
            body: XiRequest(
                side: side, players: players,
                captainId: captainId, keeperId: keeperId
            )
        )
    }

    private struct XiRequest: Encodable {
        let side: MatchSide
        let players: [MatchPlayer]
        let captainId: UUID?
        let keeperId: UUID?

        enum CodingKeys: String, CodingKey {
            case side, players
            case captainId = "captain_id"
            case keeperId = "keeper_id"
        }
    }

    private struct CommentaryRequest: Encodable {
        let over: Int
        let ballInOver: Int

        enum CodingKeys: String, CodingKey {
            case over
            case ballInOver = "ball_in_over"
        }
    }

    // MARK: Club administration

    /// The roster, with names and roles. Any member may read it; only a
    /// secretary may change it.
    static func clubMembers(clubId: UUID) async throws -> [ClubMemberDetail] {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/members"
        )
    }

    /// Add someone already on Fishers to the club, by whatever they signed up
    /// with — an email address or a mobile number.
    static func addClubMember(
        clubId: UUID,
        identifier: String,
        role: ClubRole
    ) async throws {
        struct Body: Encodable {
            let identifier: String
            let role: String
        }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/clubs/\(clubId.uuidString)/members",
            body: Body(identifier: identifier, role: role.rawValue)
        )
    }

    /// A link for somebody with no account yet: they follow it, sign up, and
    /// land in the club. Sending it is the secretary's job — share sheet,
    /// WhatsApp, however they already talk to their players.
    static func createClubInvite(clubId: UUID, email: String?) async throws -> ClubInvite {
        struct Body: Encodable {
            let target_type = "club"
            let target_id: UUID
            let invited_email: String?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/invites",
            body: Body(target_id: clubId, invited_email: email)
        )
    }

    /// The club's open link — one the whole squad joins through — or nil
    /// while it is off. Secretaries only.
    static func clubJoinLink(clubId: UUID) async throws -> ClubInvite? {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/join-link"
        )
    }

    /// Switch the open link on, or get the one already on. `fresh` turns that
    /// one off and makes a new one; whoever already joined stays in.
    static func makeClubJoinLink(clubId: UUID, fresh: Bool) async throws -> ClubInvite {
        struct Body: Encodable { let fresh: Bool }
        return try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/join-link", body: Body(fresh: fresh)
        )
    }

    static func stopClubJoinLink(clubId: UUID) async throws {
        try await NetworkService.shared.requestVoid(
            "DELETE", path: "/clubs/\(clubId.uuidString)/join-link"
        )
    }

    static func acceptInvite(token: String) async throws -> ClubInvite {
        try await NetworkService.shared.request(
            "POST", path: "/invites/\(token)/accept"
        )
    }

    /// Appoint a captain or vice captain, or stand someone down. `captain`
    /// only means something for a secretary — one who captains the side too.
    static func setMemberRole(clubId: UUID, userId: UUID, role: ClubRole, captain: Bool = false) async throws {
        struct Body: Encodable { let role: String; let captain: Bool }
        try await NetworkService.shared.requestVoid(
            "PATCH",
            path: "/clubs/\(clubId.uuidString)/members/\(userId.uuidString)",
            body: Body(role: role.rawValue, captain: captain)
        )
    }

    // MARK: Clubs list, grounds, public page, teams

    /// Your clubs a page at a time, filtered and sorted by the server.
    static func myClubs(_ filters: ClubListFilters, page: Int, perPage: Int = 20) async throws -> APIPage<ClubMembershipRow> {
        var components = URLComponents()
        components.path = "/me/clubs"
        components.queryItems = filters.queryItems(page: page, perPage: perPage)
        return try await NetworkService.shared.request("GET", path: components.string ?? tr("/me/clubs"))
    }

    static func venues(clubId: UUID) async throws -> [Venue] {
        try await NetworkService.shared.request("GET", path: "/clubs/\(clubId.uuidString)/venues")
    }

    static func createVenue(clubId: UUID, name: String, address: String?) async throws -> Venue {
        struct Body: Encodable { let name: String; let address: String? }
        return try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/venues", body: Body(name: name, address: address)
        )
    }

    static func clubPage(clubId: UUID) async throws -> ClubPageSettings {
        try await NetworkService.shared.request("GET", path: "/clubs/\(clubId.uuidString)/page")
    }

    /// Only what changed is applied; `nil` fields are left alone by the API.
    static func updateClubPage(clubId: UUID, _ page: ClubPageSettings, publish: Bool? = nil) async throws -> ClubPageSettings {
        struct Body: Encodable {
            let slug: String?
            let tagline, about, ground, contact_email: String?
            let founded_year: Int?
            let icon_player_id: UUID?
            let public_page: Bool?
        }
        return try await NetworkService.shared.request(
            "PATCH", path: "/clubs/\(clubId.uuidString)/page",
            body: Body(
                slug: page.slug, tagline: page.tagline, about: page.about, ground: page.ground,
                contact_email: page.contactEmail, founded_year: page.foundedYear,
                icon_player_id: page.iconPlayerId ?? ClubPageSettings.noIconPlayer,
                public_page: publish
            )
        )
    }

    static func teamMembers(teamId: UUID) async throws -> [TeamMemberRow] {
        try await NetworkService.shared.request("GET", path: "/teams/\(teamId.uuidString)/members")
    }

    static func sharedPlayerCard(token: String) async throws -> SharedPlayerCard {
        try await NetworkService.shared.request("GET", path: "/players/card/\(token)")
    }

    /// An invite addressed to an account — it arrives as a notification and
    /// the player still has to accept it.
    static func invite(userId: UUID, toClub clubId: UUID? = nil, toTeam teamId: UUID? = nil) async throws {
        struct Body: Encodable { let target_type: String; let target_id: UUID; let invited_user_id: UUID }
        let body = teamId.map { Body(target_type: "team", target_id: $0, invited_user_id: userId) }
            ?? Body(target_type: "club", target_id: clubId!, invited_user_id: userId)
        try await NetworkService.shared.requestVoid("POST", path: "/invites", body: body)
    }

    static func removeClubMember(clubId: UUID, userId: UUID) async throws {
        try await NetworkService.shared.requestVoid(
            "DELETE", path: "/clubs/\(clubId.uuidString)/members/\(userId.uuidString)"
        )
    }

    static func clubSettings(clubId: UUID) async throws -> ClubSettings {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/settings"
        )
    }

    /// Status only — see `ClubPlan`. A 404 from an API older than plans.
    static func clubPlan(clubId: UUID) async throws -> ClubPlan {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/plan"
        )
    }

    /// Whether the club takes card payments through its own Stripe account.
    /// A 404 from an API older than Stripe Connect; callers use `try?` and
    /// simply leave the row out.
    static func clubStripe(clubId: UUID) async throws -> ClubStripeStatus {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/stripe"
        )
    }

    /// Secretary only, checked by the server (403 for anyone else). Opens the
    /// club's own Stripe account if it has none and answers with Stripe's
    /// onboarding page. No `return_to`: Stripe sends the secretary back to the
    /// brand's own website, and the app asks again when it is in front.
    static func connectClubStripe(clubId: UUID) async throws -> StripeOnboardingLink {
        try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/stripe/connect",
            body: [String: String]()
        )
    }

    /// Secretary only: ask Stripe how the club's account is now.
    static func refreshClubStripe(clubId: UUID) async throws -> ClubStripeStatus {
        try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/stripe/refresh"
        )
    }

    /// Secretary only: stop taking cards into the club's account. Every
    /// officer is told, and it goes in the club's payment audit trail.
    static func disconnectClubStripe(clubId: UUID) async throws -> ClubStripeStatus {
        try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/stripe/disconnect"
        )
    }

    /// Re-authenticate before changing the club's Stripe key: the password,
    /// or a code for someone who signs in without one.
    static func stepUp(password: String? = nil, code: String? = nil) async throws -> StepUpToken {
        var body: [String: String] = [:]
        if let password { body["password"] = password }
        if let code { body["code"] = code }
        return try await NetworkService.shared.request("POST", path: "/auth/step-up", body: body)
    }

    static func sendStepUpCode() async throws -> StepUpCodeSent {
        try await NetworkService.shared.request(
            "POST", path: "/auth/step-up/code", body: [String: String]()
        )
    }

    /// Secretary only, with a fresh step-up. The key goes straight to the
    /// server, which checks it with Stripe and keeps it in Vault; the reply
    /// carries only its last four.
    static func saveClubStripeKey(clubId: UUID, key: String, stepUp: String) async throws -> ClubOwnKey {
        try await NetworkService.shared.request(
            "PUT", path: "/clubs/\(clubId.uuidString)/stripe/key",
            body: ["restricted_key": key], headers: ["X-Step-Up": stepUp]
        )
    }

    static func removeClubStripeKey(clubId: UUID, stepUp: String) async throws -> ClubOwnKey {
        try await NetworkService.shared.request(
            "DELETE", path: "/clubs/\(clubId.uuidString)/stripe/key",
            headers: ["X-Step-Up": stepUp]
        )
    }

    static func updateClubSettings(
        clubId: UUID,
        _ settings: ClubSettings
    ) async throws -> ClubSettings {
        try await NetworkService.shared.request(
            "PATCH", path: "/clubs/\(clubId.uuidString)/settings", body: settings
        )
    }

    // MARK: Clubs

    static func clubs() async throws -> [Club] {
        try await NetworkService.shared.request("GET", path: "/clubs")
    }

    static func createClub(
        name: String,
        sports: [String],
        informal: Bool = false,
        visibility: String = "invite_only",
        description: String? = nil
    ) async throws -> Club {
        struct Body: Encodable {
            let name: String
            let sport_types: [String]
            let is_informal_group: Bool
            let visibility: String
            let description: String?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/clubs",
            body: Body(
                name: name,
                sport_types: sports,
                is_informal_group: informal,
                visibility: visibility,
                description: description
            )
        )
    }

    static func createTeam(clubId: UUID, name: String, sport: String) async throws -> Team {
        struct Body: Encodable {
            let name: String
            let sport: String
        }
        return try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/teams",
            body: Body(name: name, sport: sport)
        )
    }

    static func teams(clubId: UUID) async throws -> [Team] {
        try await NetworkService.shared.request("GET", path: "/clubs/\(clubId.uuidString)/teams")
    }

    /// `GET /events` pages now, so the array has to be unwrapped. The app asks
    /// for a big first page rather than paging: a season's fixtures on one
    /// screen is what a phone shows, and 200 is the server's ceiling anyway.
    static func events(
        clubId: UUID? = nil,
        cricketSeason: Bool = false,
        page: Int = 1,
        perPage: Int = 200
    ) async throws -> [Event] {
        try await eventPage(
            clubId: clubId, cricketSeason: cricketSeason, page: page, perPage: perPage
        ).items
    }

    static func eventPage(
        clubId: UUID? = nil,
        cricketSeason: Bool = false,
        page: Int = 1,
        perPage: Int = 200
    ) async throws -> APIPage<Event> {
        var path = "/events?page=\(page)&per_page=\(perPage)&"
        if let clubId { path += "club_id=\(clubId.uuidString)&" }
        if cricketSeason { path += "cricket_season=true&" }
        return try await NetworkService.shared.request("GET", path: path)
    }

    static func createEvent(_ body: CreateEventBody) async throws -> Event {
        try await NetworkService.shared.request("POST", path: "/events", body: body)
    }

    static func event(id: UUID) async throws -> Event {
        try await NetworkService.shared.request("GET", path: "/events/\(id.uuidString)")
    }

    /// Only what changed is sent; the answer is the fixture as it now stands.
    static func updateEvent(id: UUID, _ body: UpdateEventBody) async throws -> Event {
        try await NetworkService.shared.request("PATCH", path: "/events/\(id.uuidString)", body: body)
    }

    /// 409 with a sentence for a fixture with money or a scorecard on it —
    /// that one is called off instead.
    static func deleteEvent(id: UUID) async throws {
        try await NetworkService.shared.requestVoid("DELETE", path: "/events/\(id.uuidString)")
    }

    // MARK: Fixtures

    static func myFixtures(from: Date, to: Date) async throws -> [MyFixture] {
        var components = URLComponents()
        components.path = "/events/mine"
        let iso = ISO8601DateFormatter()
        components.queryItems = [
            URLQueryItem(name: "from", value: iso.string(from: from)),
            URLQueryItem(name: "to", value: iso.string(from: to)),
        ]
        // `+` in a timestamp would be read as a space; the formatter writes Z.
        return try await NetworkService.shared.request("GET", path: components.string ?? tr("/events/mine"))
    }

    /// A whole set of days at once — "every Saturday this month".
    static func setAvailability(dates: [String], status: AvailabilityStatus) async throws -> [Availability] {
        struct Body: Encodable { let dates: [String]; let status: String }
        return try await NetworkService.shared.request(
            "POST", path: "/availability/bulk", body: Body(dates: dates, status: status.rawValue)
        )
    }

    /// Recorded at the door: `cash` or `transfer`.
    static func markTicketPaid(_ ticketId: UUID, method: String) async throws {
        struct Body: Encodable { let method: String }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/tickets/\(ticketId.uuidString)/mark-paid", body: Body(method: method)
        )
    }

    static func withdrawEntrant(_ entrantId: UUID) async throws {
        try await NetworkService.shared.requestVoid("POST", path: "/entrants/\(entrantId.uuidString)/withdraw")
    }

    /// Fill empty places from the reserve list, in the captain's order.
    static func promoteReserves(eventId: UUID) async throws {
        try await NetworkService.shared.requestVoid("POST", path: "/events/\(eventId.uuidString)/selection/promote")
    }

    static func rsvp(eventId: UUID, status: RsvpStatus) async throws {
        struct Body: Encodable { let status: String }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/events/\(eventId.uuidString)/rsvp",
            body: Body(status: status.rawValue)
        )
    }

    static func attendees(eventId: UUID) async throws -> [AttendeeSummary] {
        try await NetworkService.shared.request("GET", path: "/events/\(eventId.uuidString)/attendees")
    }

    static func availability(from: String, to: String) async throws -> [Availability] {
        try await NetworkService.shared.request(
            "GET", path: "/availability?from=\(from)&to=\(to)"
        )
    }

    static func setAvailability(date: String, status: AvailabilityStatus) async throws -> Availability {
        struct Body: Encodable { let date: String; let status: String }
        return try await NetworkService.shared.request(
            "POST", path: "/availability",
            body: Body(date: date, status: status.rawValue)
        )
    }

    static func products(clubId: UUID) async throws -> [Product] {
        try await NetworkService.shared.request("GET", path: "/clubs/\(clubId.uuidString)/products")
    }

    /// What is for sale across every club, not just this one.
    ///
    /// A club with a spare set of pads needs a bigger room than its own
    /// membership, so this is the whole app's marketplace.
    static func marketplace(condition: String? = nil, search: String? = nil) async throws -> [Product] {
        var items: [URLQueryItem] = []
        if let condition { items.append(URLQueryItem(name: "condition", value: condition)) }
        if let search, !search.isEmpty { items.append(URLQueryItem(name: "q", value: search)) }
        var path = "/marketplace"
        if !items.isEmpty {
            var comps = URLComponents()
            comps.queryItems = items
            path += "?\(comps.percentEncodedQuery ?? "")"
        }
        return try await NetworkService.shared.request("GET", path: path)
    }

    /// One listing, in full, as the person asking for it is allowed to see it.
    static func marketItem(_ id: UUID) async throws -> MarketListing {
        try await NetworkService.shared.request("GET", path: "/marketplace/\(id.uuidString)")
    }

    /// Open a conversation with whoever is selling it.
    ///
    /// The one place a stranger may start a thread: everywhere else a direct
    /// conversation needs a shared club. Asking twice returns the same thread
    /// rather than a second one, so the button is safe to press again.
    static func enquire(about productId: UUID) async throws -> EnquiryStarted {
        try await NetworkService.shared.request(
            "POST", path: "/marketplace/\(productId.uuidString)/enquire"
        )
    }

    static func placeOrder(clubId: UUID, eventId: UUID?, items: [(UUID, Int)]) async throws -> Order {
        struct Item: Encodable { let product_id: UUID; let quantity: Int }
        struct Body: Encodable {
            let club_id: UUID
            let event_id: UUID?
            let items: [Item]
        }
        struct Resp: Decodable { let order: Order }
        let resp: Resp = try await NetworkService.shared.request(
            "POST", path: "/orders",
            body: Body(
                club_id: clubId,
                event_id: eventId,
                items: items.map { Item(product_id: $0.0, quantity: $0.1) }
            )
        )
        return resp.order
    }

    // MARK: Scores from the wider game

    /// Internationals and domestic cricket.
    ///
    /// Answered from our own database. The feed behind it allows a hundred
    /// requests a day for the whole deployment, so it is read by a background
    /// job and never by a phone — which is why this can be called as freely as
    /// any other endpoint.
    static func worldScores() async throws -> WorldScores {
        try await NetworkService.shared.request("GET", path: "/cricket/world-scores")
    }

    /// One outside match in full.
    ///
    /// Costs the server a request for this one match, where the list costs one
    /// for every match being played anywhere — so it is guarded there: a
    /// finished card is fetched once and never again, and several people
    /// opening the same match at once cost one request between them.
    static func worldMatch(_ id: String) async throws -> WorldMatchDetailView {
        try await NetworkService.shared.request("GET", path: "/cricket/world-scores/\(id)")
    }

    // MARK: Cricket scoring

    /// `matchId` is chosen on the device, so a match started with no signal
    /// registers under the id its local event log already uses.
    static func createCricketMatch(
        eventId: UUID,
        matchId: UUID? = nil,
        oversLimit: Int,
        homeName: String,
        awayName: String,
        opponentClubId: UUID? = nil
    ) async throws -> CricketMatchDTO {
        struct Body: Encodable {
            let match_id: UUID?
            let overs_limit: Int
            let home_name: String
            let away_name: String
            let opponent_club_id: UUID?
        }
        return try await NetworkService.shared.request(
            "POST", path: "/events/\(eventId.uuidString)/cricket-match",
            body: Body(
                match_id: matchId, overs_limit: oversLimit,
                home_name: homeName, away_name: awayName,
                opponent_club_id: opponentClubId
            )
        )
    }

    static func cricketMatchForEvent(eventId: UUID) async throws -> CricketMatchDTO {
        try await NetworkService.shared.request(
            "GET", path: "/events/\(eventId.uuidString)/cricket-match"
        )
    }

    static func cricketMatch(id: UUID) async throws -> CricketMatchDTO {
        try await NetworkService.shared.request("GET", path: "/cricket/matches/\(id.uuidString)")
    }

    /// Fixtures with their match state already joined on — score, status and
    /// result in the row.
    ///
    /// One request answers "what is happening right now", which the alternative
    /// could not: asking `/events` and then `/events/{id}/cricket-match` for
    /// every cricket fixture is a request per fixture, on a phone, at a ground.
    /// `state` is `live`, `upcoming` or `finished`.
    static func cricketFixtures(
        clubId: UUID? = nil,
        state: String? = nil,
        search: String? = nil,
        newestFirst: Bool = false,
        page: Int = 1,
        perPage: Int = 20
    ) async throws -> APIPage<CricketFixtureRow> {
        var components = URLComponents()
        components.queryItems = [
            .init(name: "page", value: String(page)),
            .init(name: "per_page", value: String(perPage)),
            .init(name: "order", value: newestFirst ? "desc" : "asc"),
        ]
        if let clubId { components.queryItems?.append(.init(name: "club_id", value: clubId.uuidString)) }
        if let state { components.queryItems?.append(.init(name: "state", value: state)) }
        // One letter matches most of the table; the API refuses it anyway.
        if let search = search?.trimmingCharacters(in: .whitespaces), search.count >= 2 {
            components.queryItems?.append(.init(name: "q", value: search))
        }
        return try await NetworkService.shared.request(
            "GET", path: "/cricket/fixtures?\(components.percentEncodedQuery ?? "")"
        )
    }

    /// `force` takes the match off a scorer whose phone has died mid-innings.
    static func claimScorer(
        matchId: UUID,
        deviceId: String,
        force: Bool = false
    ) async throws -> CricketMatchDTO {
        struct Body: Encodable { let device_id: String; let force: Bool }
        return try await NetworkService.shared.request(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/claim-scorer",
            body: Body(device_id: deviceId, force: force)
        )
    }

    static func postCricketEvents(
        matchId: UUID,
        deviceId: String,
        events: [ScoringEvent]
    ) async throws -> CricketMatchDTO {
        struct Body: Encodable {
            let device_id: String
            let events: [ScoringEvent]
        }
        return try await NetworkService.shared.request(
            "POST", path: "/cricket/matches/\(matchId.uuidString)/events",
            body: Body(device_id: deviceId, events: events)
        )
    }

    static func cricketScorecard(matchId: UUID) async throws -> MatchState {
        try await NetworkService.shared.request(
            "GET", path: "/cricket/matches/\(matchId.uuidString)/scorecard"
        )
    }

    /// Mint a secure live scoreboard link. Pass `postToChat: true` to also drop
    /// it into club chat; external WhatsApp/Mail shares usually leave it false.
    static func shareScoreboard(matchId: UUID, postToChat: Bool = false) async throws -> ScoreboardShareResponse {
        struct Body: Encodable {
            let post_to_chat: Bool
            let ttl_hours: Int
        }
        return try await NetworkService.shared.request(
            "POST",
            path: "/cricket/matches/\(matchId.uuidString)/share",
            body: Body(post_to_chat: postToChat, ttl_hours: 48)
        )
    }

    // MARK: Profile picture

    /// The server sniffs the real bytes and rejects anything that is not a
    /// JPEG, PNG or WebP, so the mime type sent here is a hint, not a claim
    /// it will be believed on.
    static func uploadAvatar(_ data: Data, mimeType: String = "image/jpeg") async throws -> PublicUser {
        try await NetworkService.shared.upload(
            path: "/me/avatar",
            fileName: "avatar.\(mimeType.hasSuffix("png") ? "png" : "jpg")",
            mimeType: mimeType,
            data: data
        )
    }

    // MARK: Season stats (Play-Cricket)

    static func mySeasonStats(season: Int? = nil) async throws -> MeStatsResponse {
        var path = "/me/stats"
        if let season { path += "?season=\(season)" }
        return try await NetworkService.shared.request("GET", path: path)
    }

    static func clubSeasonBoard(clubId: UUID, season: Int = 2026) async throws -> ClubSeasonBoard {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/stats?season=\(season)"
        )
    }

    // MARK: Season stats (match by match)

    /// Your season, worked out from the matches scored on the app. Both
    /// arguments optional: the API picks the latest season and every club.
    static func myGame(season: Int? = nil, clubId: UUID? = nil) async throws -> PlayerGame {
        var query: [String] = []
        if let season { query.append("season=\(season)") }
        if let clubId { query.append("club_id=\(clubId.uuidString)") }
        let suffix = query.isEmpty ? "" : "?" + query.joined(separator: "&")
        return try await NetworkService.shared.request("GET", path: "/me/game\(suffix)")
    }

    /// A club-mate's season. 403 for anybody who does not share a club.
    static func playerGame(userId: UUID, season: Int? = nil) async throws -> PlayerGame {
        let suffix = season.map { "?season=\($0)" } ?? ""
        return try await NetworkService.shared.request(
            "GET", path: "/users/\(userId.uuidString)/game\(suffix)"
        )
    }

    /// The club's record and leaderboards. Members only.
    static func clubSeason(clubId: UUID, season: Int? = nil) async throws -> ClubSeason {
        let suffix = season.map { "?season=\($0)" } ?? ""
        return try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/season\(suffix)"
        )
    }

    /// Who closing the season would email. Refused for anybody who cannot
    /// manage the club's operations.
    static func seasonClosePreview(clubId: UUID, season: Int) async throws -> SeasonClosePreview {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/seasons/\(season)/close"
        )
    }

    /// Close the season and queue every member's email. Once only: a second
    /// close is a 409.
    static func closeSeason(clubId: UUID, season: Int) async throws -> SeasonClosed {
        try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/seasons/\(season)/close"
        )
    }

    static func syncClubStats(clubId: UUID) async throws {
        struct Resp: Decodable {
            let status: String
            let message: String
        }
        let _: Resp = try await NetworkService.shared.request(
            "POST", path: "/clubs/\(clubId.uuidString)/stats/sync"
        )
    }
}

struct CreateEventBody: Codable {
    let club_id: UUID
    /// The other side, when they are a club on Fishers — their players are
    /// asked whether they can play too.
    var opponent_club_id: UUID? = nil
    let team_id: UUID?
    let sport: String
    let event_subtype: String
    let title: String
    let venue_id: UUID?
    let start_at: Date
    let end_at: Date
    let recurrence_rule: String?
    let capacity: Int?
    let fee_amount_cents: Int?
    let metadata: [String: JSONValue]?
    /// An optional cost, sent together or not at all: `split_total` or
    /// `per_player`, in the club's minor units. Nil fields are left out of the
    /// JSON, so a body without a cost is exactly what it always was.
    var cost_mode: String? = nil
    var cost_amount_cents: Int? = nil
    var cost_note: String? = nil
}

/// `PATCH /events/{id}`: each field nil is "leave it alone". The ground is
/// one level deeper — `.some(nil)` is "not decided yet", sent as an explicit
/// null, which is not the same as leaving the key out.
struct UpdateEventBody: Encodable, Equatable {
    var title: String?
    var startAt: Date?
    var endAt: Date?
    var venueId: UUID??

    var isEmpty: Bool { self == UpdateEventBody() }

    /// What the form changed from the fixture as it was.
    static func changes(from event: Event, title: String, start: Date, end: Date, venueId: UUID?) -> UpdateEventBody {
        var body = UpdateEventBody()
        let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        if title != event.title { body.title = title }
        if start != event.startAt { body.startAt = start }
        if end != event.endAt { body.endAt = end }
        if venueId != event.venueId { body.venueId = .some(venueId) }
        return body
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        try c.encodeIfPresent(title, forKey: .title)
        try c.encodeIfPresent(startAt, forKey: .startAt)
        try c.encodeIfPresent(endAt, forKey: .endAt)
        // encodeIfPresent would drop the inner nil and the ground would never
        // clear.
        if let venueId { try c.encode(venueId, forKey: .venueId) }
    }

    private enum Keys: String, CodingKey {
        case title
        case startAt = "start_at"
        case endAt = "end_at"
        case venueId = "venue_id"
    }
}

// MARK: - Umpiring

extension FishersAPI {
    static func myUmpiring() async throws -> UmpireProfile {
        try await NetworkService.shared.request("GET", path: "/me/umpiring")
    }

    static func umpiring(of userId: UUID) async throws -> UmpireProfile {
        try await NetworkService.shared.request("GET", path: "/users/\(userId.uuidString)/umpiring")
    }

    /// Both fields are "leave it alone" when nil, which is what a PATCH of one
    /// of them means. Clearing the note is `.some(nil)`, which the API reads as
    /// an explicit null rather than an omission.
    static func setUmpiring(umpires: Bool? = nil, note: String?? = nil) async throws -> UmpireProfile {
        struct Body: Encodable {
            let umpires: Bool?
            let note: String??

            func encode(to encoder: Encoder) throws {
                var c = encoder.container(keyedBy: Keys.self)
                if let umpires { try c.encode(umpires, forKey: .umpires) }
                // encodeIfPresent would drop the inner nil and the note would
                // never clear. This is the one case where encoding an explicit
                // null is the point.
                if let note { try c.encode(note, forKey: .note) }
            }
            enum Keys: String, CodingKey { case umpires, note }
        }
        return try await NetworkService.shared.request(
            "PATCH", path: "/me/umpiring", body: Body(umpires: umpires, note: note)
        )
    }

    static func pendingUmpireReviews() async throws -> [PendingUmpireReview] {
        try await NetworkService.shared.request("GET", path: "/me/umpiring/pending")
    }

    static func matchUmpires(matchId: UUID) async throws -> [MatchUmpire] {
        try await NetworkService.shared.request(
            "GET", path: "/cricket/matches/\(matchId.uuidString)/umpires"
        )
    }

    static func reviewUmpire(
        matchId: UUID, umpireId: UUID, rating: Int, comment: String?
    ) async throws -> UmpireReview {
        struct Body: Encodable { let rating: Int; let comment: String? }
        return try await NetworkService.shared.request(
            "PUT",
            path: "/cricket/matches/\(matchId.uuidString)/umpires/\(umpireId.uuidString)/review",
            body: Body(rating: rating, comment: comment)
        )
    }

    static func withdrawUmpireReview(matchId: UUID, umpireId: UUID) async throws {
        try await NetworkService.shared.requestVoid(
            "DELETE",
            path: "/cricket/matches/\(matchId.uuidString)/umpires/\(umpireId.uuidString)/review"
        )
    }

    static func clubUmpires(clubId: UUID) async throws -> [AvailableUmpire] {
        try await NetworkService.shared.request(
            "GET", path: "/clubs/\(clubId.uuidString)/umpires"
        )
    }
}

// MARK: - Reporting something, and blocking somebody

extension FishersAPI {
    /// Tell us something is wrong. Reporting the same thing twice while the
    /// first is still open is one report, which the API decides rather than
    /// the screen.
    static func report(
        _ kind: ReportSubjectKind,
        id subjectId: UUID,
        reason: ReportReason,
        note: String?
    ) async throws {
        struct Body: Encodable {
            let subject_kind: String
            let subject_id: UUID
            let reason: String
            let note: String?
        }
        let trimmed = note?.trimmingCharacters(in: .whitespacesAndNewlines)
        try await NetworkService.shared.requestVoid(
            "POST",
            path: "/reports",
            body: Body(
                subject_kind: kind.rawValue,
                subject_id: subjectId,
                reason: reason.rawValue,
                note: (trimmed?.isEmpty ?? true) ? nil : trimmed
            )
        )
    }

    static func block(userId: UUID) async throws {
        struct Body: Encodable { let user_id: UUID }
        try await NetworkService.shared.requestVoid(
            "POST", path: "/me/blocks", body: Body(user_id: userId)
        )
    }

    static func unblock(userId: UUID) async throws {
        try await NetworkService.shared.requestVoid(
            "DELETE", path: "/me/blocks/\(userId.uuidString)"
        )
    }

    static func blockedUsers() async throws -> [BlockedUser] {
        try await NetworkService.shared.request("GET", path: "/me/blocks")
    }
}
