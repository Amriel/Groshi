import SwiftUI

/// Правий стовпчик рядка: сума, під нею пояснення.
struct SideColumn<Amount: View, Note: View>: View {
    @ViewBuilder var amount: Amount
    @ViewBuilder var note: Note
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        let stacked = size.isAccessibilitySize
        VStack(alignment: stacked ? .leading : .trailing, spacing: 1) {
            amount
            note
                .font(.footnote)
                .monospacedDigit()
                .foregroundStyle(Theme.textMute)
                .multilineTextAlignment(stacked ? .leading : .trailing)
                // Пояснення переноситься, а не обрізається, коли суму стискають.
                .fixedSize(horizontal: false, vertical: true)
        }
        // Довга сума йде під назву: і там блок лишається правою колонкою.
        .frame(maxWidth: .infinity, alignment: stacked ? .leading : .trailing)
    }
}

/// Замість списку, якого немає.
struct NothingCard: View {
    let text: String

    var body: some View {
        Card(padding: 16) {
            Text(verbatim: text).font(.subheadline).foregroundStyle(Theme.textMute)
        }
    }
}

/// Велика сума з підписом над нею і, можливо, рядками під нею.
struct SummaryCard<Below: View>: View {
    let label: String
    let total: Sum
    var alt: Sum?
    @ViewBuilder var below: Below

    var body: some View {
        Card(padding: 16) {
            Text(verbatim: label).font(.footnote).foregroundStyle(Theme.textMute).padding(.bottom, 2)
            SumText(total)
                .font(.largeTitle.weight(.bold))
                .foregroundStyle(Theme.text)
            if let alt { AltSum(sum: alt) }
            below
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 2)
        }
        .accessibilityElement(children: .combine)
    }
}
