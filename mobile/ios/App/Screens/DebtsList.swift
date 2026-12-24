import SwiftUI

/// Борги за людьми, як на Mac; лише перегляд.
struct DebtsList: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.rehearsal) private var rehearsal
    @State private var seen = Seen()
    @State private var floor: CGFloat = 0

    var body: some View {
        let debts = ledger.debts(now: model.now)
        VStack(alignment: .leading, spacing: 14) {
            if debts.people.isEmpty && debts.back.isEmpty {
                NothingCard(text: "Боргів немає. Їх додають на Mac.")
            } else {
                SummaryCard(label: "Вам винні", total: debts.total, alt: debts.totalAlt) { Text(verbatim: debts.note) }
                if !debts.people.isEmpty {
                    Card {
                        Divided(debts.people) { person in
                            group(person.who, person.count, person.sum, person.items,
                                  open: periods.openDebtors.contains(person.key)) {
                                periods.openDebtors.formSymmetricDifference([person.key])
                            }
                        }
                    }
                }
                if !debts.back.isEmpty {
                    Card {
                        group("Повернуті", debts.backCount, nil, debts.back, open: periods.backOpen) {
                            periods.backOpen.toggle()
                        }
                    }
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        // Згортання внизу сторінки не має зсувати рядки під пальцем.
        .frame(maxWidth: .infinity, minHeight: floor, alignment: .top)
        .onGeometryChange(for: CGFloat.self) { $0.bounds(of: .scrollView)?.maxY ?? 0 } action: { seen.bottom = $0 }
        .onAppear {
            guard rehearsal.open == "debts" else { return }
            periods.openDebtors = Set(debts.people.map(\.key))
            periods.backOpen = true
        }
    }

    private func group(_ title: String, _ count: String, _ sum: Sum?, _ rows: [DebtRow], open: Bool,
                       flip: @escaping () -> Void) -> some View
    {
        VStack(spacing: 0) {
            Button {
                floor = seen.bottom
                withAnimation(still ? nil : .easeInOut(duration: 0.2), flip)
            } label: {
                RowLine(title: title, sub: count, lines: 2) {
                    Arrow(open: open)
                } tail: {
                    if let sum { SumText(sum) }
                }
            }
            .buttonStyle(RowPress())
            .expands(open)
            if open {
                VStack(spacing: 0) {
                    ForEach(rows.indices, id: \.self) { index in
                        Rule()
                        RowLine(title: rows[index].title, sub: rows[index].sub, lines: 3, ink: Theme.textDim) {
                            Color.clear.frame(width: 14, height: 1)
                        } tail: {
                            SumText(rows[index].sum)
                        }
                    }
                }
                .transition(.opacity)
            }
        }
    }
}
