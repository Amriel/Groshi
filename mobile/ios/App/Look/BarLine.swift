import SwiftUI

/// Рядок зі смугою: частка паперу, платник дивідендів, рік.
struct BarLine: View {
    let bar: PortBar
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            TitleAmount(stacked: size.isAccessibilitySize) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: bar.name)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(Theme.text)
                        .lineLimit(size.isAccessibilitySize ? 3 : 2)
                    if !bar.note.isEmpty {
                        Text(verbatim: bar.note).font(.footnote).monospacedDigit().foregroundStyle(Theme.textMute)
                            .accessibilityLabel(Text(verbatim: PhraseText.spoken(bar.note)))
                    }
                }
                SideColumn {
                    SumText(bar.sum).foregroundStyle(Theme.text)
                } note: {
                    if !bar.share.isEmpty { Text(verbatim: bar.share) }
                }
                .font(.subheadline.weight(.semibold))
            }
            Meter(share: bar.width, ink: ink, mark: bar.mark)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private var ink: Color {
        switch bar.sum.tone {
        case .good: Theme.success
        case .bad: Theme.danger
        case .plain: Theme.slot(1)
        }
    }
}

/// Смуга з часткою і, можливо, рискою цілі.
struct Meter: View {
    let share: Double
    var ink = Theme.slot(1)
    var mark: Double?

    var body: some View {
        GeometryReader { space in
            let width = space.size.width
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.surface3).frame(height: 6)
                // Мала частка не має зникати зовсім.
                Capsule().fill(ink).frame(width: share > 0 ? max(6, width * min(1, share)) : 0, height: 6)
                if let mark {
                    Theme.text.frame(width: 2, height: 14).offset(x: max(0, min(width - 2, width * mark - 1)))
                }
            }
        }
        // Місце під риску є завжди: рядки з ціллю й без неї однакові.
        .frame(height: 14)
        .accessibilityHidden(true)
    }
}
