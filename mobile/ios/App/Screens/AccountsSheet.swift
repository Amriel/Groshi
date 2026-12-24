import SwiftUI

extension AppModel {
    func presentAccounts(in ledger: Ledger) {
        let rows = ledger.accounts()
        present("accounts") { AccountsSheet(rows: rows) }
    }
}

/// Рахунки банку: залишок у своїй валюті, під ним — у валюті показу.
struct AccountsSheet: View {
    let rows: [AccountRow]
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: "Рахунки банку")
                .font(.title2.weight(.bold))
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .foregroundStyle(Theme.text)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            Card(fill: Theme.surface2) {
                Divided(rows) { row in
                    // Обрізана назва рахунку не каже, чий це залишок.
                    RowLine(title: row.name, lines: 6) {
                    } tail: {
                        SideColumn {
                            SumText(row.balance)
                        } note: {
                            if let sum = row.uah { SumText(sum) }
                        }
                    }
                }
            }
            .padding(.vertical, 14)
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }
                .buttonStyle(Quiet())
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }
}
