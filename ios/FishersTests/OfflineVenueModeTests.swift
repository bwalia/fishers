import XCTest
import SwiftData
@testable import Fishers

/// Offline venue mode stores a pending `CreateEventBody` on the local match and
/// reloads fixtures from disk. Both must survive an encode → decode round trip
/// with ISO-8601 dates (the same strategy the sync service uses).
final class OfflineVenueModeTests: XCTestCase {
    func testCreateEventBodyRoundTrip() throws {
        let start = Date(timeIntervalSince1970: 1_725_000_000)
        let body = CreateEventBody(
            club_id: UUID(uuidString: "a1f63def-c9c9-4bf0-8ee1-6f375a59d402")!,
            opponent_club_id: UUID(uuidString: "b2f63def-c9c9-4bf0-8ee1-6f375a59d403")!,
            team_id: nil,
            sport: "cricket",
            event_subtype: "friendly",
            title: "Lords v Hemel",
            venue_id: nil,
            start_at: start,
            end_at: start.addingTimeInterval(4 * 3600),
            recurrence_rule: nil,
            capacity: 22,
            fee_amount_cents: nil,
            metadata: [
                "opposition": .string("Hemel"),
                "home_name": .string("Lords"),
            ]
        )

        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let data = try encoder.encode(body)

        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let decoded = try decoder.decode(CreateEventBody.self, from: data)

        XCTAssertEqual(decoded.club_id, body.club_id)
        XCTAssertEqual(decoded.opponent_club_id, body.opponent_club_id)
        XCTAssertEqual(decoded.title, "Lords v Hemel")
        XCTAssertEqual(decoded.sport, "cricket")
        XCTAssertEqual(decoded.event_subtype, "friendly")
        XCTAssertEqual(decoded.capacity, 22)
        XCTAssertEqual(
            decoded.start_at.timeIntervalSince1970,
            body.start_at.timeIntervalSince1970,
            accuracy: 1
        )
        if case let .string(away)? = decoded.metadata?["opposition"] {
            XCTAssertEqual(away, "Hemel")
        } else {
            XCTFail("opposition metadata missing")
        }
    }

    func testOfflineCacheFixturesRoundTrip() throws {
        let row = CricketFixtureRow(
            eventId: UUID(uuidString: "7aabb058-cce2-44f6-bcd6-466a55f10747")!,
            clubId: UUID(uuidString: "a1f63def-c9c9-4bf0-8ee1-6f375a59d402")!,
            title: "Lords vs Hemel — live",
            startAt: Date(timeIntervalSince1970: 1_725_000_000),
            eventStatus: "scheduled",
            matchId: UUID(uuidString: "b19e7f6b-75ad-47b8-9d19-14932c99ad78")!,
            matchStatus: "live",
            homeName: "Lords",
            awayName: "Hemel",
            hasScorer: true,
            score: "20/1 (1.2 ov)",
            result: nil
        )
        let page = APIPage(
            items: [row], total: 1, page: 1, perPage: 20, hasMore: false
        )
        OfflineCache.saveFixtures(page, state: "live")
        let snap = OfflineCache.loadFixtures(state: "live")
        XCTAssertEqual(snap?.total, 1)
        XCTAssertEqual(snap?.rows.first?.sides, "Lords v Hemel")
        XCTAssertEqual(snap?.rows.first?.score, "20/1 (1.2 ov)")

        let event = OfflineCache.loadEvent(id: row.eventId)
        XCTAssertEqual(event?.title, row.title)
        XCTAssertEqual(event?.clubId, row.clubId)
    }

    /// The team sheet's last resort at a ground with no signal. If this comes
    /// back empty the scorer is typing twenty-two names by hand, and none of
    /// them attach to a real profile.
    func testRosterRoundTripKeepsWhoCaptains() throws {
        let club = UUID(uuidString: "a1f63def-c9c9-4bf0-8ee1-6f375a59d402")!
        let skipper = UUID(uuidString: "b19e7f6b-75ad-47b8-9d19-14932c99ad78")!
        OfflineCache.saveRoster(clubId: club, players: [
            OfflineCache.CachedPlayer(id: skipper, name: "Arjun Mehta", isCaptain: true),
            OfflineCache.CachedPlayer(id: UUID(), name: "Tom Fisher", isCaptain: false),
        ])

        let loaded = OfflineCache.loadRoster(clubId: club)
        XCTAssertEqual(loaded.count, 2)
        XCTAssertEqual(loaded.first?.name, "Arjun Mehta")
        XCTAssertEqual(loaded.filter { $0.isCaptain == true }.map(\.id), [skipper])
    }

    /// A club this device has never opened reads as empty, not as a crash —
    /// the sheet falls through to typed names and the match still starts.
    func testRosterForAnUnseenClubIsEmpty() throws {
        XCTAssertTrue(OfflineCache.loadRoster(clubId: UUID()).isEmpty)
    }

    /// The cached roster is deliberately not the member record. This file is
    /// unencrypted in Application Support, so if someone widens `CachedPlayer`
    /// to carry contact details, this fails.
    func testCachedRosterCarriesNoContactDetails() throws {
        let encoded = try JSONEncoder().encode(
            OfflineCache.CachedPlayer(id: UUID(), name: "Arjun Mehta", isCaptain: true)
        )
        let json = String(decoding: encoded, as: UTF8.self).lowercased()
        for field in ["email", "phone", "address", "avatar"] {
            XCTAssertFalse(json.contains(field), "\(field) must not reach the disk cache")
        }
    }

    func testLocalMatchHasPendingWorkIncludesPendingEvent() throws {
        // Mirror the flag the sync sweep uses — a fixture minted offline must
        // count as pending even before any ball is bowled.
        let schema = Schema([LocalCricketMatch.self, LocalScoringEvent.self])
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        let container = try ModelContainer(for: schema, configurations: config)
        let context = ModelContext(container)

        let state = MatchState(oversLimit: 20, homeName: "Lords", awayName: "Hemel")
        let match = LocalCricketMatch(
            matchId: UUID(),
            eventId: UUID(),
            clubId: UUID(),
            deviceId: "test-device",
            homeName: "Lords",
            awayName: "Hemel",
            oversLimit: 20,
            state: state,
            needsRemoteCreate: true
        )
        context.insert(match)

        XCTAssertTrue(match.hasPendingWork)
        match.needsRemoteCreate = false
        XCTAssertFalse(match.hasPendingWork)
        match.pendingEventJSON = Data("{}".utf8)
        XCTAssertTrue(match.hasPendingWork)
    }

    /// "3 balls saved on this device" counts balls: not the toss or the team
    /// sheets, which wait with them, and not one that was taken back.
    @MainActor
    func testBallsWaitingCountsOnlyBalls() throws {
        let container = try ModelContainer(
            for: LocalCricketMatch.self, LocalScoringEvent.self,
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
        let store = CricketMatchStore(eventId: UUID(), clubId: UUID())
        store.replaceContext(container.mainContext)
        try store.openLocal(homeName: "Lords", awayName: "Hemel", oversLimit: 20)
        let home = (1...11).map { MatchPlayer(id: UUID(), name: "Home \($0)") }
        let away = (1...11).map { MatchPlayer(id: UUID(), name: "Away \($0)") }
        func bowl(_ runs: UInt8) {
            store.append(.deliveryRecorded(
                runs: runs, isLegal: true, isBoundaryFour: false, isBoundarySix: false, shortRuns: 0, shot: nil
            ))
        }
        for kind: ScoringEventKind in [
            .matchPrepared(oversLimit: 20, homeName: "Lords", awayName: "Hemel"),
            .conditionsProposed(conditions: .standard(overs: 20), by: .home, byName: "Home 1"),
            .conditionsAgreed(side: .away, captainName: "Away 1"),
            .tossRecorded(winner: .home, decision: .bat),
            .xiSelected(side: .home, players: home, captainId: home[0].id, keeperId: home[1].id),
            .xiSelected(side: .away, players: away, captainId: away[0].id, keeperId: away[1].id),
            .inningsStarted(
                inningsIndex: 0, batting: .home,
                strikerId: home[0].id, nonStrikerId: home[1].id, bowlerId: away[0].id
            ),
        ] { store.append(kind) }
        XCTAssertNil(store.lastError)
        XCTAssertEqual(store.ballsWaiting, 0)

        bowl(1); bowl(2)
        XCTAssertEqual(store.ballsWaiting, 2)
        store.append(.undoLast)
        XCTAssertEqual(store.ballsWaiting, 1)

        store.markSynced(clientIds: Set(store.pendingEvents().map(\.clientEventId)), remoteState: nil)
        XCTAssertEqual(store.ballsWaiting, 0)
        bowl(4)
        XCTAssertEqual(store.ballsWaiting, 1)
        withExtendedLifetime(container) {}
    }
}
