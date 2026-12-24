import SwiftUI

extension AppModel {
    /// `id` — місце у знімку, а в новому знімку там уже інша операція. Шторка тримає копію, з
    /// якої її взяла, і свіжішу бере лише за справжнім `id` операції.
    func presentOp(_ id: UInt32, in ledger: Ledger, periods: Periods, tab: Binding<Tab>) {
        guard let card = ledger.opCard(id: id, now: now) else { return }
        present("op\(id)") {
            OpSheet(first: card, source: ledger) { to, ledger in
                self.desk?.dismissNotice()
                self.presentOp(to, in: ledger, periods: periods, tab: tab)
            } again: { op in
                guard let ledger = self.ledger, let at = ledger.findOp(id: op) else { return self.closeSheet() }
                self.presentOp(at, in: ledger, periods: periods, tab: tab)
            } same: { title in
                periods.show(period: .all, merchant: title)
                tab.wrappedValue = .ops
                self.closeSheet()
            }
        }
    }
}

/// Подробиці операції: ті самі рядки, що в картці на Mac.
struct OpSheet: View {
    /// Якою картку відкрили; змінене з неї видно за `live`.
    let first: OpCard
    let source: Ledger
    let follow: (UInt32, Ledger) -> Void
    let again: @MainActor (String) -> Void
    let same: (String) -> Void
    @Environment(AppModel.self) private var model
    /// Шторка виростає під пальцем, що щойно відкрив її в списку: друге торкання поспіль
    /// поставило б мітку, про яку ніхто не думав.
    @State private var seen = false

    /// Після зміни приходить новий знімок, і картка показує вже його.
    private var live: (card: OpCard, ledger: Ledger) {
        guard let id = first.edit?.id, let now = model.ledger, now !== source, let at = now.findOp(id: id),
              let card = now.opCard(id: at, now: model.now)
        else { return (first, source) }
        return (card, now)
    }

    var body: some View {
        let (card, ledger) = live
        content(card, ledger)
            .task {
                try? await Task.sleep(for: .milliseconds(600))
                seen = true
            }
    }

    private func content(_ card: OpCard, _ ledger: Ledger) -> some View {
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
            if let edit = card.edit, model.desk != nil {
                // Одразу під сумою: під вісьмома рядками подробиць дій ніхто б не знайшов.
                OpEdits(model: model, ledger: ledger, edit: edit, title: card.title, cat: card.cat, slot: card.slot) {
                    again(edit.id)
                }
                    .allowsHitTesting(seen)
                    .padding(.top, 8)
            } else if !card.cat.isEmpty {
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
                Divided(card.rows) { line($0, ledger) }
            }
            .padding(.top, card.edit != nil && model.desk != nil ? 8 : 14)
            .padding(.bottom, 14)
            VStack(spacing: 10) {
                Button { same(card.title) } label: { Text(verbatim: card.same) }
                    .buttonStyle(Quiet())
                Button { model.closeSheet() } label: { Text(verbatim: "Готово") }
                    .buttonStyle(Quiet())
            }
            // Назва мерчанта в кнопці: на найбільших шрифтах рвалися б слова.
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }

    @ViewBuilder private func line(_ row: CardRow, _ ledger: Ledger) -> some View {
        if let to = row.link {
            Button { follow(to, ledger) } label: {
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
