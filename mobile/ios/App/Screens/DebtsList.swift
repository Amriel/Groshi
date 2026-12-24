import SwiftUI

/// Борги за людьми, як на Mac; лише перегляд.
struct DebtsList: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let debts = ledger.debts(now: model.now)
        FoldRoom(spacing: 14) { fold in
            if debts.people.isEmpty && debts.back.isEmpty {
                NothingCard(text: "Боргів немає. Їх додають на Mac.")
            } else {
                SummaryCard(label: "Вам винні", total: debts.total, alt: debts.totalAlt) { Text(verbatim: debts.note) }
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
            }
        }
        .onAppear {
            guard rehearsal.open == "debts" else { return }
            periods.openDebtors = Set(debts.people.map(\.key))
            periods.backOpen = true
        }
    }

    private func group(_ title: String, _ count: String, _ sum: Sum?, _ rows: [DebtRow], open: Bool,
                       flip: @escaping () -> Void) -> some View
    {
        Fold(title: title, count: count, sum: sum, open: open, flip: flip) {
            ForEach(rows.indices, id: \.self) { index in
                Rule()
                RowLine(title: rows[index].title, sub: rows[index].sub, lines: 3, ink: Theme.textDim) {
                    Color.clear.frame(width: 14, height: 1)
                } tail: {
                    SumText(rows[index].sum)
                }
            }
        }
    }
}
