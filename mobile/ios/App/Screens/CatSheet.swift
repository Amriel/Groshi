import SwiftUI

extension AppModel {
    func presentCats(_ periods: Periods, in ledger: Ledger) {
        let cats = ledger.opCats()
        present("cats") { CatSheet(cats: cats, periods: periods) }
    }
}

/// Відбір «Операцій» за категорією: дотик вибирає й закриває.
struct CatSheet: View {
    let cats: [CatName]
    let periods: Periods
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: "Категорія")
                .font(.title2.weight(.bold))
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .foregroundStyle(Theme.text)
                .accessibilityAddTraits(.isHeader)
            Card(fill: Theme.surface2) {
                Divided(cats) { cat in
                    Button {
                        periods.pickCat(cat.name)
                        model.closeSheet()
                    } label: {
                        RowLine(title: cat.name, lines: 3) { CatDot(slot: cat.slot) } tail: {}
                    }
                    .buttonStyle(RowPress())
                }
            }
            .padding(.vertical, 14)
            Button { model.closeSheet() } label: { Text(verbatim: "Скасувати") }
                .buttonStyle(Quiet())
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }
}
