import SwiftUI

/// Підписки: скільки на місяць, активні, зупинені й знайдені, але не підтверджені.
struct SubsList: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let subs = ledger.regulars(now: model.now)
        VStack(alignment: .leading, spacing: 0) {
            if !subs.known {
                NothingCard(text: "Підписки зʼявляться, коли програма на Mac оновиться")
            } else {
                if subs.active.isEmpty && subs.stopped.isEmpty {
                    NothingCard(text: "Підтверджених підписок немає")
                } else {
                    SummaryCard(label: "На місяць", total: subs.month, alt: subs.monthAlt) {
                        SumText(subs.year, suffix: "на рік")
                        Text(verbatim: subs.count)
                    }
                    block("Активні", subs.active)
                    block("Зупинені", subs.stopped)
                }
                block("Схоже на підписки", subs.finds, note: "Підтвердити чи відхилити їх можна на Mac")
            }
        }
        .task {
            // Лише знімки симулятора: `sub:<номер>` — за порядком на екрані.
            guard let text = rehearsal.sheet, text.hasPrefix("sub:"), let at = Int(text.dropFirst(4)) else { return }
            let rows = subs.active + subs.stopped + subs.finds
            if rows.indices.contains(at) { open(rows[at]) }
        }
    }

    @ViewBuilder private func block(_ title: String, _ rows: [RegularRow], note: String? = nil) -> some View {
        if !rows.isEmpty {
            Block(title: title) {
                if let note {
                    Text(verbatim: note)
                        .font(.footnote)
                        .foregroundStyle(Theme.textMute)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.horizontal, 2)
                }
                Card {
                    Divided(rows) { row in
                        Button { open(row) } label: { RegularLine(row: row) }.buttonStyle(RowPress())
                    }
                }
            }
        }
    }

    private func open(_ row: RegularRow) {
        model.presentRegular(row.key, in: ledger, periods: periods, tab: $tab)
    }
}

private struct RegularLine: View {
    let row: RegularRow

    var body: some View {
        RowLine(title: row.title, sub: row.sub, lines: 2) {
            if !row.day.isEmpty { DateColumn(day: row.day, mon: row.mon) }
        } tail: {
            SideColumn {
                if let sum = row.sum {
                    SumText(sum)
                } else {
                    Text(verbatim: "сума невідома").foregroundStyle(Theme.textMute)
                }
            } note: {
                if let own = row.own { SumText(own) }
            }
        }
    }
}

extension AppModel {
    /// Картка рахується один раз, як в операції: її кнопка веде за тими самими даними.
    func presentRegular(_ key: String, in ledger: Ledger, periods: Periods, tab: Binding<Tab>) {
        guard let card = ledger.regularCard(now: now, key: key) else { return }
        present("sub-\(key)") { [unowned self] in
            RegularSheet(card: card) {
                if card.byName {
                    periods.show(period: .all, merchant: card.title)
                } else {
                    periods.show(period: .all, regular: RegularKey(key: key, name: card.title))
                }
                tab.wrappedValue = .ops
                self.closeSheet()
            }
        }
    }
}

private struct RegularSheet: View {
    let card: RegularCard
    let show: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SheetTitle(title: card.title, sub: card.every)
            if let sum = card.sum {
                VStack(alignment: .leading, spacing: 2) {
                    SumText(sum).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
                    if let own = card.own { AltSum(sum: own) }
                }
                .accessibilityElement(children: .combine)
            }
            Card(fill: Theme.surface2) {
                Divided(card.rows) { CardLine(row: $0) }
            }
            .padding(.vertical, 14)
            if card.find {
                Text(verbatim: "Ще не підтверджена. Підтвердити чи відхилити можна на Mac.")
                    .font(.footnote)
                    .foregroundStyle(Theme.textMute)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 2)
                    .padding(.bottom, 14)
            }
            VStack(spacing: 10) {
                if let ops = card.ops {
                    Button(action: show) { Text(verbatim: ops) }.buttonStyle(Quiet())
                }
                Button { model.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Quiet())
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }
}
