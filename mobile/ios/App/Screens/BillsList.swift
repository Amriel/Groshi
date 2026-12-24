import SwiftUI

/// Рахунки: мають заплатити, очікуються, оплачені.
struct BillsList: View {
    let model: AppModel
    let ledger: Ledger

    var body: some View {
        // Тіло читає лише `now` і знімок: око й тема не перераховують рахунки.
        let bills = ledger.bills(now: model.now)
        if bills.open.isEmpty && bills.paid.isEmpty {
            NothingCard(text: "Рахунків немає")
        } else {
            SummaryCard(label: "Мають заплатити", total: bills.total, alt: bills.totalAlt) {
                if let late = bills.late { SumText(late, suffix: "прострочено") }
                if let note = bills.note { Text(verbatim: note) }
            }
            Block(title: "Очікуються") {
                if bills.open.isEmpty {
                    NothingCard(text: "Усе оплачено")
                } else {
                    Card { Divided(bills.open) { BillButton(model: model, row: $0) } }
                }
            }
        }
        if !bills.paid.isEmpty {
            Block(title: "Оплачені") { PaidList(model: model, rows: bills.paid) }
        }
    }
}

/// Оплачених — уся історія, тож рядки ледачі. Кожен малює свій шматок картки,
/// щоб не було одного шару на десятки тисяч точок: імовірне джерело ривків.
private struct PaidList: View {
    let model: AppModel
    let rows: [BillRow]

    var body: some View {
        LazyVStack(spacing: 0) {
            // За місцем: номери рахунків не обовʼязково різні.
            ForEach(rows.indices, id: \.self) { index in
                BillButton(model: model, row: rows[index])
                    .overlay(alignment: .top) { if index > 0 { Rule() } }
                    .background { slice(first: index == 0, last: index == rows.count - 1) }
                    // Інакше натиснутий крайній рядок вилазив би за круглі кути картки.
                    .clipShape(UnevenRoundedRectangle(
                        topLeadingRadius: index == 0 ? 18 : 0, bottomLeadingRadius: index == rows.count - 1 ? 18 : 0,
                        bottomTrailingRadius: index == rows.count - 1 ? 18 : 0, topTrailingRadius: index == 0 ? 18 : 0))
            }
        }
    }

    /// Картка, довша за рядок у бік сусідів: зайве зрізає `clipped`.
    private func slice(first: Bool, last: Bool) -> some View {
        RoundedRectangle(cornerRadius: 18)
            .fill(Theme.surface)
            .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(Theme.border, lineWidth: 1))
            .padding(.top, first ? 0 : -20)
            .padding(.bottom, last ? 0 : -20)
    }
}

private struct BillButton: View {
    let model: AppModel
    let row: BillRow

    var body: some View {
        Button {
            model.desk?.dismissNotice()
            model.presentBill(row.no)
        } label: {
            BillLine(row: row)
        }
        .buttonStyle(RowPress())
    }
}

private struct BillLine: View {
    let row: BillRow

    var body: some View {
        RowLine(title: row.client, sub: invoiceTitle(row.no)) {
        } tail: {
            SideColumn {
                SumText(row.sum)
            } note: {
                Text(verbatim: row.state).foregroundStyle(row.late ? Theme.danger : Theme.textMute)
            }
        }
    }
}

/// Тими самими словами рахунок названо в «Платежах».
func invoiceTitle(_ no: String) -> String {
    let number = no.trimmingCharacters(in: .whitespaces)
    return number.isEmpty ? "Рахунок" : "Рахунок \(number)"
}
