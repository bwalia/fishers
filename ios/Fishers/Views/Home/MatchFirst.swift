import SwiftUI

/// The first thing on a member's home, for the look with the painted
/// scoreboard: a match being played now, or the next thing in the diary and
/// whether they are in. One question, one tap.
struct MatchFirst: View {
    let live: CricketFixtureRow?
    let next: Event?
    let userId: UUID?
    /// Buttons that say where to go, not links: a list draws its own arrow on
    /// a link in a row, and takes the whole row for the tap.
    let open: (UUID) -> Void

    var body: some View {
        Group {
            if let live {
                playing(live)
            } else if let next {
                NextMatch(event: next, userId: userId, open: open).id(next.id)
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    Text(t("eng.no_matches")).font(FishersTheme.title)
                    Text(t("eng.roller")).foregroundStyle(Brand.Dark.fgMuted)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .foregroundStyle(Brand.Dark.fg)
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(FishersTheme.board, in: RoundedRectangle(cornerRadius: FishersTheme.corner))
    }

    private func playing(_ match: CricketFixtureRow) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(t("lp.live"), systemImage: "circle.fill")
                .font(.subheadline.weight(.bold))
                .labelStyle(SmallDot())
                .foregroundStyle(Brand.Source.accent)
            Text(match.sides).font(FishersTheme.title)
            if let score = match.figures {
                HStack(spacing: 14) {
                    Plates(score: score.runs, size: 44)
                    Text(t("eng.overs_n", vars: ["n": score.overs]))
                        .font(.subheadline)
                        .foregroundStyle(Brand.Dark.fgMuted)
                }
            } else {
                Text(t("sr.not_started")).foregroundStyle(Brand.Dark.fgMuted)
            }
            // Whether they may score it is the fixture's answer to give, so
            // this goes to the fixture and promises only the match.
            Button { open(match.eventId) } label: {
                Text(t("eng.open_match")).font(.headline)
            }
            .buttonStyle(BoardButtonStyle(filled: true))
        }
    }
}

private struct SmallDot: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) {
            configuration.icon.imageScale(.small).font(.caption2)
            configuration.title
        }
    }
}

private struct NextMatch: View {
    let event: Event
    let userId: UUID?
    let open: (UUID) -> Void
    @State private var answer: RsvpStatus?
    @State private var saving = false
    @State private var problem: String?

    private static let answers: [(RsvpStatus, String)] = [
        (.going, "ev.playing"), (.maybe, "ev.maybe"), (.notGoing, "ld.can_t"),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(t("rest.next_up"))
                .font(.subheadline.weight(.bold))
                .foregroundStyle(Brand.Source.accent)
            Button { open(event.id) } label: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(event.title).font(FishersTheme.title).multilineTextAlignment(.leading)
                    Text(event.startAt.formatted(
                        .dateTime.weekday(.wide).day().month(.wide).hour().minute()
                            .locale(Locale(identifier: LanguageStore.shared.language.rawValue))
                    ))
                    .foregroundStyle(Brand.Dark.fgMuted)
                }
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Text(t("ev.are_you_playing")).font(.headline)
            HStack(spacing: 8) {
                ForEach(Self.answers, id: \.0) { status, words in
                    Button { Task { await say(status) } } label: {
                        HStack(spacing: 4) {
                            if answer == status { Image(systemName: "checkmark").accessibilityHidden(true) }
                            Text(t(words))
                        }
                        .font(.headline)
                    }
                    .buttonStyle(BoardButtonStyle(filled: answer == status))
                    .accessibilityAddTraits(answer == status ? .isSelected : [])
                }
            }
            .disabled(saving)
            if let problem {
                Label(problem, systemImage: "exclamationmark.triangle.fill").font(.subheadline)
            }
        }
        .task {
            // Not knowing the answer is not an error: the question is still asked.
            guard let userId, let all = try? await FishersAPI.attendees(eventId: event.id) else { return }
            answer = answer ?? all.first { $0.userId == userId }?.status
        }
    }

    private func say(_ status: RsvpStatus) async {
        let before = answer
        answer = status
        saving = true
        problem = nil
        defer { saving = false }
        do {
            try await FishersAPI.rsvp(eventId: event.id, status: status)
            UINotificationFeedbackGenerator().notificationOccurred(.success)
        } catch {
            // Never leave a player thinking the captain has an answer they have not.
            answer = before
            problem = t("eng.answer_not_saved")
            AccessibilityNotification.Announcement(t("eng.answer_not_saved")).post()
        }
    }
}

/// A button on the dark board: filled in brass, or outlined.
struct BoardButtonStyle: ButtonStyle {
    let filled: Bool

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: 6)
        configuration.label
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, minHeight: 48)
            .foregroundStyle(filled ? Brand.Ramp.ink900 : Brand.Dark.fg)
            .background(filled ? Brand.Source.accent : .clear, in: shape)
            .overlay(shape.strokeBorder(filled ? .clear : Brand.Dark.fgMuted, lineWidth: 1.5))
            .opacity(configuration.isPressed ? 0.7 : 1)
            .contentShape(shape)
    }
}

extension CricketFixtureRow {
    /// "20/1 (2.0 ov)", as the API writes it, in its two parts.
    var figures: (runs: String, overs: String)? {
        guard let score, let open = score.firstIndex(of: "(") else { return nil }
        let runs = score[..<open].trimmingCharacters(in: .whitespaces)
        let overs = score[score.index(after: open)...].prefix { $0.isNumber || $0 == "." }
        return runs.isEmpty || overs.isEmpty ? nil : (runs, String(overs))
    }
}
