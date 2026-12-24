import SwiftUI

extension AppModel {
    /// Картка рахується тут, один раз: `id` — місце у знімку, а в новому знімку
    /// там уже інша операція. Шторка тримає копію, з якої її взяла, тож і
    /// посилання всередині ведуть за тими самими даними.
    func presentOp(_ id: UInt32, in ledger: Ledger, periods: Periods, tab: Binding<Tab>) {
        guard let card = ledger.opCard(id: id, now: now) else { return }
        present("op\(id)") {
            OpSheet(card: card) { to in
                self.presentOp(to, in: ledger, periods: periods, tab: tab)
            } same: {
                periods.show(period: .all, merchant: card.title)
                tab.wrappedValue = .ops
                self.closeSheet()
            }
        }
    }
}

/// Подробиці операції: ті самі рядки, що в картці на Mac.
struct OpSheet: View {
    let card: OpCard
    let follow: (UInt32) -> Void
    let same: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: card.title)
                .font(.title2.weight(.bold))
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .foregroundStyle(Theme.text)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: 2) {
                SumText(card.amount)
                    .font(.largeTitle.weight(.bold))
                    .foregroundStyle(Theme.text)
                if let alt = card.alt { AltSum(sum: alt) }
            }
            .padding(.vertical, 6)
            if !card.cat.isEmpty {
                HStack(spacing: 6) {
                    CatDot(slot: card.slot)
                    Text(verbatim: card.cat).font(.footnote.weight(.semibold)).foregroundStyle(Theme.text)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 3)
                .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 16))
                .accessibilityElement(children: .combine)
            }
            Card(fill: Theme.surface2) {
                Divided(card.rows, row: line)
            }
            .padding(.vertical, 14)
            VStack(spacing: 10) {
                Button(action: same) { Text(verbatim: card.same) }
                    .buttonStyle(Quiet())
                Button { model.closeSheet() } label: { Text(verbatim: "Готово") }
                    .buttonStyle(Quiet())
            }
            // Назва мерчанта в кнопці: на найбільших шрифтах рвалися б слова.
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }

    @ViewBuilder private func line(_ row: CardRow) -> some View {
        if let to = row.link {
            Button { follow(to) } label: {
                HStack(spacing: 8) {
                    CardLine(row: row)
                    Arrow(open: false)
                }
                .padding(.trailing, 14)
                .contentShape(Rectangle())
            }
            .buttonStyle(RowPress())
            .accessibilityHint(Text(verbatim: "Відкриває операцію"))
        } else {
            CardLine(row: row)
        }
    }
}

/// Рядок картки: назва поля й значення, у якому суми ховає око.
struct CardLine: View {
    let row: CardRow
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let shown = hidden ? row.hidden : row.text
        // Крапки замість суми голосом нічого не кажуть.
        let spoken = hidden ? PhraseText.spoken(row.hidden) : row.spoken
        TitleAmount(stacked: size.isAccessibilitySize) {
            Text(verbatim: row.label)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Theme.textDim)
                .fixedSize(horizontal: false, vertical: true)
            Text(verbatim: shown)
                .font(.footnote.weight(.medium))
                .monospacedDigit()
                .foregroundStyle(Theme.text)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "\(row.label), \(spoken)"))
    }
}
