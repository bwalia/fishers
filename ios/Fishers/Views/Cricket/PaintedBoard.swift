import SwiftUI

/// The pieces of the painted scoreboard, for a brand with that look.
///
/// They take plain values and know nothing of the store, so the scorer, the
/// home screen and a follower's view can all hang the same board.
///
/// A score runs left to right in every language: 142/4 is read that way in
/// Urdu too.

/// A score on plates, one plate a figure. Read out as one score.
struct Plates: View {
    let score: String
    var size: CGFloat = 52

    var body: some View {
        HStack(spacing: 3) {
            ForEach(Array(score.enumerated()), id: \.offset) { _, figure in
                if figure.isNumber {
                    Text(String(figure))
                        .frame(minWidth: size * 0.6)
                        .padding(.vertical, size * 0.04)
                        .background(Brand.Dark.bg, in: RoundedRectangle(cornerRadius: 3))
                        .overlay {
                            // The split across the middle of a tin plate.
                            Rectangle().fill(.black.opacity(0.35)).frame(height: 1)
                        }
                } else {
                    Text(String(figure))
                }
            }
        }
        .font(FishersTheme.plate(size))
        .foregroundStyle(Brand.Dark.fg)
        .lineLimit(1)
        .minimumScaleFactor(0.5)
        .environment(\.layoutDirection, .leftToRight)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(score)
    }
}

/// The dark board: who is batting, the score, and what they need.
struct PaintedBoard: View {
    let team: String
    let score: String
    /// "18.4 of 20 overs"
    let overs: String
    /// "Target 169", in a chase.
    var target: String?
    /// "27 from 8 balls", in a chase; the run rate before one.
    var need: String?
    /// Rates, the stand: smaller, for a glance between overs.
    var detail: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(team).font(.headline)
                Spacer(minLength: 8)
                if let target { Text(target).font(.subheadline.weight(.semibold)) }
            }
            HStack(alignment: .center, spacing: 14) {
                Plates(score: score).layoutPriority(1)
                VStack(alignment: .leading, spacing: 2) {
                    if let need {
                        Text(need)
                            .font(FishersTheme.plate(24, relativeTo: .title2))
                            .foregroundStyle(Brand.Source.accent)
                    }
                    Text(overs)
                        .font(.subheadline)
                        .foregroundStyle(Brand.Dark.fgMuted)
                }
                .lineLimit(2)
                .minimumScaleFactor(0.8)
                Spacer(minLength: 0)
            }
            if let detail {
                Text(detail).font(.footnote).foregroundStyle(Brand.Dark.fgMuted)
            }
        }
        .foregroundStyle(Brand.Dark.fg)
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(FishersTheme.board, in: RoundedRectangle(cornerRadius: FishersTheme.corner))
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .accessibilityElement(children: .combine)
    }
}

/// A batter or the bowler, small. Who is on strike is a dot and an outline as
/// well as being first.
struct CreaseCard: View {
    let name: String
    let figures: String
    var onStrike = false
    let spoken: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 5) {
                if onStrike { Circle().fill(FishersTheme.pitch).frame(width: 8, height: 8) }
                Text(name).font(.subheadline.weight(onStrike ? .bold : .regular))
            }
            Text(figures)
                .font(FishersTheme.plate(20, relativeTo: .title3))
                .environment(\.layoutDirection, .leftToRight)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.75)
        .padding(8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(FishersTheme.cream, in: RoundedRectangle(cornerRadius: FishersTheme.corner))
        .overlay(
            RoundedRectangle(cornerRadius: FishersTheme.corner)
                .strokeBorder(onStrike ? FishersTheme.pitch : FishersTheme.hairline, lineWidth: onStrike ? 2 : 1)
        )
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
    }
}

/// The over as boxes: what was bowled, and the balls still to come. The letter
/// is always there, so a wicket is a "W" as well as a colour.
struct OverBoxes: View {
    let title: String
    let balls: [DeliveryRecord]
    /// How many legal balls the over still has in it.
    let toCome: Int

    var body: some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(balls) { ball in box(ball) }
                    ForEach(0..<max(0, toCome), id: \.self) { _ in
                        RoundedRectangle(cornerRadius: FishersTheme.corner)
                            .strokeBorder(FishersTheme.hairline, lineWidth: 1)
                            .frame(width: 32, height: 32)
                    }
                }
                .environment(\.layoutDirection, .leftToRight)
            }
            .defaultScrollAnchor(.trailing)
        }
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(balls.map(\.label).joined(separator: ", "))
    }

    private func box(_ ball: DeliveryRecord) -> some View {
        let boundary = !ball.isWicket && ball.isLegal && ball.runs >= 4
        let fill = ball.isWicket ? FishersTheme.seam : boundary ? FishersTheme.pitch : FishersTheme.raised
        let words = ball.isWicket ? FishersTheme.onSeam : boundary ? FishersTheme.onPitch : Color.primary
        return Text(ball.label)
            .font(FishersTheme.plate(18, relativeTo: .headline))
            .padding(.horizontal, 4)
            .frame(minWidth: 32, minHeight: 32)
            .background(fill, in: RoundedRectangle(cornerRadius: FishersTheme.corner))
            .foregroundStyle(words)
    }
}

/// Whether the balls have gone up. Loud only when there is no signal, and then
/// it says to carry on, because that is the question a scorer has.
struct SignalStrip: View {
    let status: SyncStatus
    let ballsWaiting: Int

    var body: some View {
        switch status {
        case .offline:
            Label(words, systemImage: "wifi.slash")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Brand.Ramp.ink900)
                .padding(.vertical, 8)
                .padding(.horizontal, 12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Brand.Source.accent, in: RoundedRectangle(cornerRadius: FishersTheme.corner))
        case .syncing:
            quiet(tr("Syncing…"), "arrow.triangle.2.circlepath")
        case .saved:
            quiet(tr("Saved"), "checkmark.circle.fill")
        }
    }

    private var words: String {
        ballsWaiting == 0
            ? t("eng.no_signal")
            : t("eng.no_signal_balls", count: ballsWaiting, vars: ["n": ballsWaiting])
    }

    private func quiet(_ words: String, _ icon: String) -> some View {
        Label(words, systemImage: icon)
            .font(.footnote)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A key for the scoring pad. Flat, square and outlined: an edge is what is
/// left to see by in full sun.
struct ScoringKeyStyle: ButtonStyle {
    enum Kind { case plain, boundary, wicket }

    var kind: Kind = .plain
    var height: CGFloat = 64
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, minHeight: height)
            .foregroundStyle(words)
            .background(fill, in: shape)
            .overlay(shape.strokeBorder(kind == .plain ? FishersTheme.keyEdge : .clear, lineWidth: 1.5))
            .opacity(isEnabled ? (configuration.isPressed ? 0.7 : 1) : 0.45)
            .contentShape(shape)
    }

    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: 6) }

    private var fill: Color {
        switch kind {
        case .plain: return FishersTheme.cream
        case .boundary: return FishersTheme.pitch
        case .wicket: return FishersTheme.seam
        }
    }

    private var words: Color {
        switch kind {
        case .plain: return .primary
        case .boundary: return FishersTheme.onPitch
        case .wicket: return FishersTheme.onSeam
        }
    }
}
