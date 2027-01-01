#if DEBUG
import SwiftData
import SwiftUI

/// The scorer, opened on a chase with eight balls to go and no signal.
///
/// Only for the UI tests, and only in a debug build: a real match can be scored
/// by one phone, so a test cannot join one a server made. Nothing is sent and
/// nothing is kept.
///
///     app.launchArguments += ["-ScoringPadForTests"]
struct ScoringPadForTests: View {
    static var isAsked: Bool { ProcessInfo.processInfo.arguments.contains("-ScoringPadForTests") }

    @StateObject private var store = CricketMatchStore(eventId: UUID(), clubId: UUID())
    @State private var ready = false
    /// Held here: a store whose container has gone stops the app.
    @State private var container = try? ModelContainer(
        for: LocalCricketMatch.self, LocalScoringEvent.self,
        configurations: ModelConfiguration(isStoredInMemoryOnly: true)
    )

    var body: some View {
        NavigationStack {
            ProgressView().navigationDestination(isPresented: $ready) {
                LiveScorerView(store: store, onDone: { ready = false })
                    .background(FishersTheme.mist.ignoresSafeArea())
                    .navigationTitle(tr("LIVE"))
                    .navigationBarTitleDisplayMode(.inline)
            }
        }
        .task {
            guard let container, store.matchId == nil else { return }
            store.replaceContext(container.mainContext)
            play()
            if let refused = store.lastError { fatalError("the match for the tests was refused: \(refused)") }
            ready = true
        }
    }

    private func play() {
        let home = side("S. Begum,T. Morgan,J. Clarke,A. Khan,R. Singh,P. Ellis,N. Ward,K. Osei,D. Hughes,M. Ali,L. Price")
        let away = side("H. Shaw,B. Turner,C. Nash,O. Reid,F. Malik,G. Lowe,E. Stone,I. Bell,W. Hart,Y. Dean,V. Cole")
        _ = try? store.openLocal(homeName: "Riverside", awayName: "Millfield", oversLimit: 20)
        let conditions = MatchConditions.standard(overs: 20)
        for kind: ScoringEventKind in [
            .matchPrepared(oversLimit: 20, homeName: "Riverside", awayName: "Millfield"),
            .conditionsProposed(conditions: conditions, by: .home, byName: "S. Begum"),
            .conditionsAgreed(side: .away, captainName: "H. Shaw"),
            .tossRecorded(winner: .away, decision: .bat),
            .xiSelected(side: .home, players: home, captainId: home[0].id, keeperId: home[1].id),
            .xiSelected(side: .away, players: away, captainId: away[0].id, keeperId: away[1].id),
        ] { store.append(kind) }

        // 168 off twenty overs, then 142 for 4 with eight balls left.
        innings(0, .away, batting: away, bowling: home, balls: (0..<120).map { $0 % 5 == 4 ? 3 : 1 })
        store.append(.inningsCompleted(declared: false, forfeited: false))
        var reply: [Int?] = (0..<108).map { $0 % 7 == 6 ? 3 : 1 }
        for out in [21, 50, 80] { reply[out] = nil }
        innings(1, .home, batting: home, bowling: away, balls: reply)
        // All but the over in hand went up before the signal went.
        store.markSynced(clientIds: Set(store.pendingEvents().map(\.clientEventId)), remoteState: nil)
        store.append(.bowlerChanged(bowlerId: away[3].id))
        [1, 4, nil, 2].forEach { ball($0, next: home[5]) }
        store.setSyncing(false, offline: true)
    }

    /// Runs off each ball, nil for a wicket.
    private func innings(_ index: UInt8, _ batting: MatchSide, batting order: [MatchPlayer], bowling: [MatchPlayer], balls: [Int?]) {
        store.append(.inningsStarted(
            inningsIndex: index, batting: batting,
            strikerId: order[0].id, nonStrikerId: order[1].id, bowlerId: bowling[0].id
        ))
        var next = 2
        for (ball, runs) in balls.enumerated() {
            if ball > 0, ball % 6 == 0 {
                store.append(.bowlerChanged(bowlerId: bowling[(ball / 6) % 5].id))
            }
            self.ball(runs, next: order[next])
            if runs == nil { next += 1 }
        }
    }

    private func ball(_ runs: Int?, next: MatchPlayer) {
        if let runs {
            store.append(.deliveryRecorded(
                runs: UInt8(runs), isLegal: true, isBoundaryFour: runs == 4, isBoundarySix: runs == 6, shortRuns: 0, shot: nil
            ))
        } else if let striker = store.state.currentInnings?.strikerId {
            store.append(.wicketRecorded(
                batterId: striker, kind: .bowled, fielderId: nil, newBatterId: next.id, runs: 0, onExtra: false
            ))
        }
    }

    private func side(_ names: String) -> [MatchPlayer] {
        names.split(separator: ",").map { MatchPlayer(id: UUID(), name: String($0)) }
    }
}
#endif
