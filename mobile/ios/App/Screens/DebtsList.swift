import SwiftUI

/// Борги за людьми, як на Mac.
struct DebtsList: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @State private var undone = false
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let debts = ledger.debts(now: model.now)
        let edits = debts.canAdd && model.desk != nil
        FoldRoom(spacing: 14) { fold in
            if debts.people.isEmpty && debts.back.isEmpty {
                NothingCard(text: edits ? "Боргів немає" : "Боргів немає. Їх додають на Mac.")
            } else {
                SummaryCard(label: "Вам винні", total: debts.total, alt: debts.totalAlt) { Text(verbatim: debts.note) }
            }
            if edits {
                Button { model.presentEntry(.newDebt) } label: { Text(verbatim: "Новий борг") }.buttonStyle(Quiet())
            }
            if !debts.people.isEmpty {
                Card {
                    Divided(debts.people) { person in
                        group(person.who, person.count, person.sum, person.items,
                              open: periods.openDebtors.contains(person.key)) {
                            fold { periods.openDebtors.formSymmetricDifference([person.key]) }
                        }
                    }
                }
            }
            if !debts.back.isEmpty {
                Card {
                    group("Повернуті", debts.backCount, nil, debts.back, open: periods.backOpen) {
                        fold { periods.backOpen.toggle() }
                    }
                }
            }
            if let desk = model.desk {
                UndoRow(model: model, ledger: ledger, desk: desk, asked: undone, place: .debts) { undone = true }
            }
        }
        .onAppear {
            guard rehearsal.open == "debts" else { return }
            periods.openDebtors = Set(debts.people.map(\.key))
            periods.backOpen = true
        }
        .task {
            // Лише знімки симулятора: `debt:<номер>` — за порядком на екрані.
            guard let text = rehearsal.sheet, text.hasPrefix("debt:"), let at = Int(text.dropFirst(5)) else { return }
            let keys = (debts.people.flatMap(\.items) + debts.back).map(\.key)
            if keys.indices.contains(at), let key = keys[at] { open(key) }
        }
    }

    private func group(_ title: String, _ count: String, _ sum: Sum?, _ rows: [DebtRow], open: Bool,
                       flip: @escaping () -> Void) -> some View
    {
        Fold(title: title, count: count, sum: sum, open: open, flip: flip) {
            ForEach(rows.indices, id: \.self) { index in
                Rule()
                if let key = rows[index].key {
                    Button { self.open(key) } label: { line(rows[index]) }.buttonStyle(RowPress())
                } else {
                    line(rows[index])
                }
            }
        }
    }

    private func line(_ row: DebtRow) -> some View {
        RowLine(title: row.title, sub: row.sub, lines: 3, ink: Theme.textDim) {
            Color.clear.frame(width: 14, height: 1)
        } tail: {
            SumText(row.sum)
        }
    }

    private func open(_ key: String) {
        model.desk?.dismissNotice()
        model.presentDebt(key, periods: periods, tab: $tab)
    }
}

extension AppModel {
    /// Лише ключ: чи повернули, щоразу каже найсвіжіший знімок.
    func presentDebt(_ key: String, periods: Periods, tab: Binding<Tab>) {
        guard ledger?.debtCard(key: key, now: now) != nil else { return }
        present("debt-\(key)") { [unowned self] in DebtSheet(model: self, key: key, periods: periods, tab: tab) }
    }
}

private struct DebtSheet: View {
    let model: AppModel
    let key: String
    let periods: Periods
    @Binding var tab: Tab
    /// Шторка виростає під пальцем, що щойно відкрив її в списку.
    @State private var seen = false

    var body: some View {
        let card = model.ledger?.debtCard(key: key, now: model.now)
        VStack(alignment: .leading, spacing: 0) {
            SheetTitle(title: card?.title ?? "Борг", sub: card?.sub)
            if let card {
                SumText(card.sum).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
                Card(fill: Theme.surface2) {
                    PlainLine(label: "Хто винен", value: card.who)
                    Rule()
                    PlainLine(label: "Стан", value: card.back ? "Повернули" : "Ще не повернули")
                }
                .padding(.vertical, 14)
            } else {
                Text(verbatim: "Такого боргу вже немає")
                    .font(.subheadline)
                    .foregroundStyle(Theme.textMute)
                    .padding(.bottom, 14)
            }
            actions(card)
        }
        .task {
            try? await Task.sleep(for: .milliseconds(600))
            seen = true
        }
    }

    private func actions(_ card: DebtCard?) -> some View {
        let desk = model.desk
        return VStack(spacing: 10) {
            if let desk, let card, card.can {
                NoticeLine(text: desk.notice?.text, good: desk.notice?.good ?? false)
                let button = Button { mark(desk, !card.back) } label: {
                    Text(verbatim: desk.action == .returned(key) ? "Записую…" : card.back ? "Ще не повернули" : "Повернули")
                }
                .disabled(desk.action != nil)
                .allowsHitTesting(seen)
                if card.back { button.buttonStyle(Quiet()) } else { button.buttonStyle(Main()) }
            }
            if let op = card?.op, let ledger = model.ledger, let at = ledger.findOp(id: op) {
                Button {
                    model.desk?.dismissNotice()
                    model.presentOp(at, in: ledger, periods: periods, tab: $tab)
                } label: { Text(verbatim: "Показати операцію") }
                    .buttonStyle(Quiet())
            }
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Quiet())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func mark(_ desk: Desk, _ back: Bool) {
        guard let ledger = model.ledger else { return }
        Task {
            await desk.send(.returned(key)) { try $0.prepareDebtBack(ledger: ledger, key: key, back: back) }
        }
    }
}

/// «Назва — значення» без сум.
private struct PlainLine: View {
    let label: String
    let value: String

    var body: some View {
        CardLine(row: CardRow(label: label, text: value, hidden: value, spoken: value, link: nil))
    }
}
