import SwiftUI

/// Один день — один елемент ледачого списку.
struct OpsDay: View {
    let day: OpDay
    let open: (OpRow) -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TitleAmount(stacked: size.isAccessibilitySize) {
                Text(verbatim: day.title)
                    .fixedSize(horizontal: false, vertical: true)
                PhraseText(day.sums)
            }
            .font(.footnote.weight(.semibold))
            .foregroundStyle(Theme.textMute)
            .padding(.horizontal, 2)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
            Card {
                Divided(day.rows) { row in
                    OpLine(row: row) { open(row) }
                }
            }
        }
        .padding(.top, 20)
    }
}

/// Рядок операції.
struct OpLine: View {
    let row: OpRow
    var lines = 1
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            RowLine(title: row.title, sub: row.sub, lines: lines) {
                CatDot(slot: row.slot)
            } tail: {
                SumText(row.sum)
            }
        }
        .buttonStyle(RowPress())
    }
}

/// Рядок списку не за датою: картка складається з окремих рядків ледачого списку.
struct OpsFlatRow: View {
    let row: OpRow
    let first: Bool
    let last: Bool
    let open: () -> Void

    var body: some View {
        let top: CGFloat = first ? 18 : 0
        let bottom: CGFloat = last ? 18 : 0
        let shape = UnevenRoundedRectangle(topLeadingRadius: top, bottomLeadingRadius: bottom,
                                           bottomTrailingRadius: bottom, topTrailingRadius: top)
        VStack(spacing: 0) {
            if !first { Rule() }
            // Тут у підписі ще й дата: в один рядок (чи три великим шрифтом) вона витіснила б решту.
            OpLine(row: row, lines: 5, open: open)
        }
        .background(Theme.surface)
        .clipShape(shape)
        // Обвід лише з боків і на краях картки: між рядками його ховає обрізання.
        .overlay {
            shape.strokeBorder(Theme.border, lineWidth: 1)
                .padding(.top, first ? 0 : -2)
                .padding(.bottom, last ? 0 : -2)
                .allowsHitTesting(false)
                .clipped()
        }
        .padding(.top, first ? 20 : 0)
    }
}

struct OpsNote: View {
    let text: String

    var body: some View {
        Text(verbatim: text)
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
    }
}
